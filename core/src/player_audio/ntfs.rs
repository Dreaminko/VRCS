//! Read-only, bounded NTFS extent discovery. No volume writes or file exports.
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use zeroize::Zeroizing;

const LIMIT: usize = 64 * 1024 * 1024;
const USA_STRIDE: usize = 512;
const MAX_ATTRIBUTES_PER_RECORD: usize = 2048;
const MAX_EXTENSION_RECORDS: usize = 8192;
const MAX_RUNS_PER_ATTR: usize = 65_536;
const MAX_TOTAL_RUNS: usize = 524_288;
const ROOT_DIRECTORY_RECORD: u64 = 5;
const MAX_PATH_DEPTH: usize = 32;
const I30_NAME_UTF16LE: [u8; 8] = [b'$', 0, b'I', 0, b'3', 0, b'0', 0];
const BAD: &str = "Unsupported or inconsistent NTFS metadata";

fn word(bytes: &[u8], at: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        bytes.get(at..at + 2).ok_or(BAD)?.try_into().unwrap(),
    ))
}
fn dword(bytes: &[u8], at: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        bytes.get(at..at + 4).ok_or(BAD)?.try_into().unwrap(),
    ))
}
fn qword(bytes: &[u8], at: usize) -> Result<u64, String> {
    Ok(u64::from_le_bytes(
        bytes.get(at..at + 8).ok_or(BAD)?.try_into().unwrap(),
    ))
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    pub vcn: u64,
    pub lcn: Option<u64>,
    pub count: u64,
}

fn runs(bytes: &[u8], vcn: u64) -> Result<Vec<Run>, String> {
    runs_inner(bytes, vcn).inspect_err(|_| {
        tracing::warn!(
            start_vcn = vcn,
            bytes_len = bytes.len(),
            "invalid NTFS mapping pairs runlist"
        );
    })
}

fn runs_inner(bytes: &[u8], mut vcn: u64) -> Result<Vec<Run>, String> {
    let mut cursor = 0;
    let mut lcn = 0i64;
    let mut result = Vec::new();
    while let Some(&header) = bytes.get(cursor) {
        cursor += 1;
        if header == 0 {
            return Ok(result);
        }
        let (length, offset) = ((header & 15) as usize, (header >> 4) as usize);
        if !(1..=8).contains(&length) || offset > 8 || result.len() >= MAX_RUNS_PER_ATTR {
            return Err(BAD.into());
        }
        let mut value = [0; 8];
        value[..length].copy_from_slice(bytes.get(cursor..cursor + length).ok_or(BAD)?);
        cursor += length;
        let count = u64::from_le_bytes(value);
        if count == 0 {
            return Err(BAD.into());
        }
        let physical = if offset == 0 {
            None
        } else {
            let data = bytes.get(cursor..cursor + offset).ok_or(BAD)?;
            let mut signed = if data[offset - 1] & 128 != 0 {
                [255; 8]
            } else {
                [0; 8]
            };
            signed[..offset].copy_from_slice(data);
            lcn = lcn.checked_add(i64::from_le_bytes(signed)).ok_or(BAD)?;
            Some(u64::try_from(lcn).map_err(|_| BAD)?)
        };
        cursor += offset;
        result.push(Run {
            vcn,
            lcn: physical,
            count,
        });
        vcn = vcn.checked_add(count).ok_or(BAD)?;
    }
    Err(BAD.into())
}

fn normalize_runs(list: &mut Vec<Run>) -> Result<(), String> {
    list.sort_by_key(|r| r.vcn);
    if list.len() > MAX_TOTAL_RUNS {
        tracing::warn!(runs = list.len(), "NTFS runlist exceeds total run limit");
        return Err(BAD.into());
    }
    let mut merged: Vec<Run> = Vec::with_capacity(list.len());
    for current in list.drain(..) {
        if let Some(prev) = merged.last_mut() {
            let prev_end = prev.vcn.checked_add(prev.count).ok_or(BAD)?;
            if current.vcn < prev_end {
                tracing::warn!(
                    prev_vcn = prev.vcn,
                    prev_count = prev.count,
                    next_vcn = current.vcn,
                    "overlapping NTFS runlist extents"
                );
                return Err(BAD.into());
            }
            let contiguous = match (prev.lcn, current.lcn) {
                (None, None) => true,
                (Some(l1), Some(l2)) => l1.checked_add(prev.count) == Some(l2),
                _ => false,
            };
            if current.vcn == prev_end && contiguous {
                prev.count = prev.count.checked_add(current.count).ok_or(BAD)?;
                continue;
            }
        }
        merged.push(current);
    }
    *list = merged;
    Ok(())
}

fn fixup(bytes: &mut [u8]) -> Result<(), String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(USA_STRIDE) {
        return Err(BAD.into());
    }
    let at = word(bytes, 4)? as usize;
    let count = word(bytes, 6)? as usize;
    if count != bytes.len() / USA_STRIDE + 1 {
        return Err(BAD.into());
    }
    let update = bytes.get(at..at + count * 2).ok_or(BAD)?.to_vec();
    for i in 1..count {
        let tail = i * USA_STRIDE - 2;
        if bytes.get(tail..tail + 2) != Some(&update[..2]) {
            return Err(BAD.into());
        }
        bytes[tail..tail + 2].copy_from_slice(&update[i * 2..i * 2 + 2]);
    }
    Ok(())
}

fn decode_cluster_size(sector: usize, raw: u8) -> Option<u64> {
    let sectors_per_cluster = match raw {
        v @ 1..=0x80 if v.is_power_of_two() => u64::from(v),
        v @ 0xF4..=0xFF => 1u64 << (256u32 - u32::from(v)),
        _ => return None,
    };
    let cluster = (sector as u64).checked_mul(sectors_per_cluster)?;
    (1..=2 * 1024 * 1024).contains(&cluster).then_some(cluster)
}

struct Attribute<'a> {
    kind: u32,
    bytes: &'a [u8],
    unnamed: bool,
}
impl Attribute<'_> {
    fn is_i30_or_unnamed(&self) -> Result<bool, String> {
        let chars = usize::from(self.bytes[9]);
        if chars == 0 {
            return Ok(true);
        }
        let at = word(self.bytes, 10)? as usize;
        let end = at.checked_add(chars * 2).ok_or(BAD)?;
        Ok(self.bytes.get(at..end).ok_or(BAD)? == I30_NAME_UTF16LE)
    }
    fn resident(&self) -> Result<&[u8], String> {
        if self.bytes[8] != 0 {
            return Err(BAD.into());
        }
        let size = dword(self.bytes, 16)? as usize;
        let at = word(self.bytes, 20)? as usize;
        self.bytes
            .get(at..at.checked_add(size).ok_or(BAD)?)
            .ok_or_else(|| BAD.into())
    }
    fn runs(&self) -> Result<Vec<Run>, String> {
        if self.bytes[8] != 1 {
            return Err(BAD.into());
        }
        runs(
            self.bytes
                .get(word(self.bytes, 32)? as usize..)
                .ok_or(BAD)?,
            qword(self.bytes, 16)?,
        )
    }
}
fn attributes(record: &[u8]) -> Result<Vec<Attribute<'_>>, String> {
    let mut at = word(record, 20)? as usize;
    let mut result = Vec::new();
    while at + 4 <= record.len() {
        let kind = dword(record, at)?;
        if kind == u32::MAX {
            return Ok(result);
        }
        let length = dword(record, at + 4).inspect_err(|_| {
            tracing::warn!(
                at,
                kind,
                record_len = record.len(),
                "truncated NTFS attribute header"
            );
        })? as usize;
        if length < 24 || result.len() >= MAX_ATTRIBUTES_PER_RECORD {
            tracing::warn!(
                at,
                kind,
                length,
                count = result.len(),
                "invalid NTFS attribute record header"
            );
            return Err(BAD.into());
        }
        let Some(bytes) = record.get(at..at.checked_add(length).ok_or(BAD)?) else {
            tracing::warn!(
                at,
                kind,
                length,
                record_len = record.len(),
                "NTFS attribute exceeds FILE record"
            );
            return Err(BAD.into());
        };
        result.push(Attribute {
            kind,
            bytes,
            unnamed: bytes[9] == 0,
        });
        at += length;
    }
    tracing::warn!(
        at,
        record_len = record.len(),
        "NTFS FILE record missing attribute end marker"
    );
    Err(BAD.into())
}

fn attr_list_entry_matches(entry: &[u8], kind: u32, kinds: &[u32]) -> Result<bool, String> {
    if !kinds.contains(&kind) {
        return Ok(false);
    }
    let name_chars = usize::from(entry[6]);
    if kind == 0x80 {
        return Ok(name_chars == 0);
    }
    if matches!(kind, 0x90 | 0xa0 | 0xb0) && name_chars != 0 {
        let name_at = usize::from(entry[7]);
        let name_end = name_at.checked_add(name_chars * 2).ok_or(BAD)?;
        return Ok(entry.get(name_at..name_end).ok_or(BAD)? == I30_NAME_UTF16LE);
    }
    Ok(true)
}

pub(super) struct Ntfs<R> {
    disk: R,
    pub sector: usize,
    pub cluster: u64,
    record_size: usize,
    mft: Vec<Run>,
}

impl<R: Read + Seek> Ntfs<R> {
    #[cfg(test)]
    pub(super) fn scan_fixture(disk: R) -> Self {
        Self {
            disk,
            sector: 512,
            cluster: 512,
            record_size: 1024,
            mft: Vec::new(),
        }
    }

    #[cfg(windows)]
    /// Each parallel scanner needs an independently opened volume handle:
    /// duplicating a File would share its seek position on Windows.
    pub(super) fn with_reader<T: Read + Seek>(&self, disk: T) -> Ntfs<T> {
        Ntfs {
            disk,
            sector: self.sector,
            cluster: self.cluster,
            record_size: self.record_size,
            mft: self.mft.clone(),
        }
    }

    pub(super) fn new(disk: R) -> Result<Self, String> {
        let mut fs = Self {
            disk,
            sector: 4096,
            cluster: 0,
            record_size: 0,
            mft: Vec::new(),
        };
        let boot = fs.read_at(0, 4096)?;
        if boot.get(3..11) != Some(b"NTFS    ") {
            return Err("Pagefile volume must use NTFS".into());
        }
        fs.sector = word(&boot, 11)? as usize;
        if ![512, 1024, 2048, 4096].contains(&fs.sector) {
            tracing::warn!(sector = fs.sector, "unsupported NTFS sector size");
            return Err(BAD.into());
        }
        let spc_raw = boot[13];
        let Some(cluster) = decode_cluster_size(fs.sector, spc_raw) else {
            tracing::warn!(sector = fs.sector, spc_raw, "unsupported NTFS cluster size");
            return Err(BAD.into());
        };
        fs.cluster = cluster;
        let code = boot[64] as i8;
        fs.record_size = if code > 0 {
            (u64::from(code as u8) * fs.cluster) as usize
        } else {
            1usize
                .checked_shl(u32::from(code.unsigned_abs()))
                .ok_or(BAD)?
        };
        if !(512..=65536).contains(&fs.record_size) {
            tracing::warn!(
                sector = fs.sector,
                cluster = fs.cluster,
                spc_raw,
                record_size = fs.record_size,
                "unsupported NTFS MFT record size"
            );
            return Err(BAD.into());
        }
        let mut record = fs.read_at(
            qword(&boot, 48)?.checked_mul(fs.cluster).ok_or(BAD)?,
            fs.record_size,
        )?;
        if record.get(..4) != Some(b"FILE") {
            tracing::warn!(
                sector = fs.sector,
                cluster = fs.cluster,
                record_size = fs.record_size,
                "invalid NTFS $MFT record 0 signature"
            );
            return Err(BAD.into());
        }
        if let Err(err) = fixup(&mut record) {
            tracing::warn!(
                sector = fs.sector,
                cluster = fs.cluster,
                record_size = fs.record_size,
                "NTFS $MFT record 0 fixup failed"
            );
            return Err(err);
        }
        for attr in attributes(&record)? {
            if attr.kind == 0x80 && attr.unnamed {
                fs.mft.extend(attr.runs()?);
            }
        }
        normalize_runs(&mut fs.mft)?;
        for reference in fs.attribute_list_extensions(&record, 0, &[0x80])? {
            let ext = fs.record(reference)?;
            for attr in attributes(&ext)? {
                if attr.kind == 0x80 && attr.unnamed {
                    fs.mft.extend(attr.runs()?);
                }
            }
            normalize_runs(&mut fs.mft)?;
        }
        if fs.mft.is_empty() {
            return Err("NTFS MFT extents are unavailable".into());
        }
        Ok(fs)
    }

    pub(super) fn read_at(
        &mut self,
        offset: u64,
        length: usize,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        let mut data = Zeroizing::new(Vec::new());
        let bytes = self.read_at_into(offset, length, &mut data)?.to_vec();
        Ok(Zeroizing::new(bytes))
    }

    /// Reuse the pagefile scan buffer; allocating and wiping it per chunk is
    /// particularly expensive in debug builds. Keep its full initialized length
    /// so the caller's Zeroizing owner also wipes any unused tail on drop.
    pub(super) fn read_at_into<'a>(
        &mut self,
        offset: u64,
        length: usize,
        data: &'a mut Vec<u8>,
    ) -> Result<&'a [u8], String> {
        if length > LIMIT {
            return Err(BAD.into());
        }
        let start = offset / self.sector as u64 * self.sector as u64;
        let skip = (offset - start) as usize;
        let aligned = (length + skip).div_ceil(self.sector) * self.sector;
        let mut pad = data.as_ptr().align_offset(self.sector);
        if pad == usize::MAX || data.len() < pad.saturating_add(aligned) {
            data.resize(aligned + self.sector, 0);
            pad = data.as_ptr().align_offset(self.sector);
        }
        if pad == usize::MAX || pad.saturating_add(aligned) > data.len() {
            return Err(BAD.into());
        }
        self.disk
            .seek(SeekFrom::Start(start))
            .map_err(|e| format!("Cannot seek pagefile volume: {e}"))?;
        self.disk
            .read_exact(&mut data[pad..pad + aligned])
            .map_err(|e| format!("Cannot read pagefile volume: {e}"))?;
        Ok(&data[pad + skip..pad + skip + length])
    }

    pub(super) fn range_is_sparse(&self, list: &[Run], offset: u64, length: u64) -> bool {
        if length == 0 {
            return true;
        }
        let mut position = offset;
        let end = offset.saturating_add(length);
        while position < end {
            let vcn = position / self.cluster;
            let Some(run) = find_run(list, vcn) else {
                return false;
            };
            if run.lcn.is_some() {
                return false;
            }
            let within = position % self.cluster;
            let Some(available) = (run.count - (vcn - run.vcn))
                .checked_mul(self.cluster)
                .map(|bytes| bytes - within)
            else {
                return false;
            };
            if available == 0 {
                return false;
            }
            position = position.saturating_add(available).min(end);
        }
        true
    }

    fn read_runs(
        &mut self,
        list: &[Run],
        offset: u64,
        length: usize,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        if length > LIMIT {
            return Err(BAD.into());
        }
        let mut result = Zeroizing::new(Vec::with_capacity(length));
        let mut position = offset;
        while result.len() < length {
            let vcn = position / self.cluster;
            let Some(run) = find_run(list, vcn) else {
                tracing::warn!(
                    vcn,
                    runs = list.len(),
                    cluster = self.cluster,
                    "NTFS runlist missing VCN"
                );
                return Err(BAD.into());
            };
            let within = position % self.cluster;
            let available = (run.count - (vcn - run.vcn))
                .checked_mul(self.cluster)
                .ok_or(BAD)?
                - within;
            let take =
                (length - result.len()).min(usize::try_from(available).unwrap_or(usize::MAX));
            if let Some(lcn) = run.lcn {
                let physical = lcn
                    .checked_add(vcn - run.vcn)
                    .and_then(|v| v.checked_mul(self.cluster))
                    .and_then(|v| v.checked_add(within))
                    .ok_or(BAD)?;
                result.extend_from_slice(&self.read_at(physical, take)?);
            } else {
                let size = result.len() + take;
                result.resize(size, 0);
            }
            position += take as u64;
        }
        Ok(result)
    }

    /// Read a logical range across fragmented/sparse extents without per-chunk
    /// allocations. Callers retain the full initialized buffers for zeroization.
    pub(super) fn read_runs_into<'a>(
        &mut self,
        list: &[Run],
        offset: u64,
        length: usize,
        output: &'a mut Vec<u8>,
        scratch: &'a mut Vec<u8>,
    ) -> Result<&'a [u8], String> {
        if length > LIMIT {
            return Err(BAD.into());
        }
        // Scan a contiguous physical range directly from its read buffer.
        // Only fragmented/sparse ranges need the assembly buffer below.
        let vcn = offset / self.cluster;
        if let Some(run) = find_run(list, vcn) {
            let within = offset % self.cluster;
            let available = (run.count - (vcn - run.vcn))
                .checked_mul(self.cluster)
                .ok_or(BAD)?
                - within;
            if let Some(lcn) = run.lcn.filter(|_| length as u64 <= available) {
                let physical = lcn
                    .checked_add(vcn - run.vcn)
                    .and_then(|v| v.checked_mul(self.cluster))
                    .and_then(|v| v.checked_add(within))
                    .ok_or(BAD)?;
                return self.read_at_into(physical, length, scratch);
            }
        }
        if output.len() < length {
            output.resize(length, 0);
        }
        let mut copied = 0;
        while copied < length {
            let position = offset.checked_add(copied as u64).ok_or(BAD)?;
            let vcn = position / self.cluster;
            let Some(run) = find_run(list, vcn) else {
                tracing::warn!(
                    vcn,
                    runs = list.len(),
                    cluster = self.cluster,
                    "NTFS runlist missing VCN"
                );
                return Err(BAD.into());
            };
            let within = position % self.cluster;
            let available = (run.count - (vcn - run.vcn))
                .checked_mul(self.cluster)
                .ok_or(BAD)?
                - within;
            let take = (length - copied).min(usize::try_from(available).unwrap_or(usize::MAX));
            if let Some(lcn) = run.lcn {
                let physical = lcn
                    .checked_add(vcn - run.vcn)
                    .and_then(|v| v.checked_mul(self.cluster))
                    .and_then(|v| v.checked_add(within))
                    .ok_or(BAD)?;
                output[copied..copied + take]
                    .copy_from_slice(self.read_at_into(physical, take, scratch)?);
            } else {
                output[copied..copied + take].fill(0);
            }
            copied += take;
        }
        Ok(&output[..length])
    }

    fn record(&mut self, number: u64) -> Result<Zeroizing<Vec<u8>>, String> {
        let mut bytes = self.read_runs(
            &self.mft.clone(),
            number.checked_mul(self.record_size as u64).ok_or(BAD)?,
            self.record_size,
        )?;
        if bytes.get(..4) != Some(b"FILE") {
            tracing::warn!(record = number, "invalid NTFS FILE record signature");
            return Err(BAD.into());
        }
        if let Err(err) = fixup(&mut bytes) {
            tracing::warn!(record = number, "NTFS FILE record fixup failed");
            return Err(err);
        }
        Ok(bytes)
    }

    fn attribute_list_extensions(
        &mut self,
        record: &[u8],
        base: u64,
        kinds: &[u32],
    ) -> Result<Vec<u64>, String> {
        let mut extensions = Vec::new();
        let mut seen = HashSet::from([base]);
        for attr in attributes(record)? {
            if attr.kind != 0x20 {
                continue;
            }
            let list = if attr.bytes[8] == 0 {
                Zeroizing::new(
                    attr.resident()
                        .inspect_err(|_| {
                            tracing::warn!(base, "invalid resident NTFS $ATTRIBUTE_LIST");
                        })?
                        .to_vec(),
                )
            } else {
                let size = usize::try_from(qword(attr.bytes, 48)?).map_err(|_| BAD)?;
                self.read_runs(&attr.runs()?, 0, size).inspect_err(|_| {
                    tracing::warn!(
                        base,
                        size,
                        "failed to read non-resident NTFS $ATTRIBUTE_LIST"
                    );
                })?
            };
            let mut at = 0;
            while at < list.len() {
                let Some(length) = word(&list, at + 4).ok().map(usize::from) else {
                    tracing::warn!(
                        base,
                        at,
                        list_len = list.len(),
                        "truncated NTFS $ATTRIBUTE_LIST entry"
                    );
                    return Err(BAD.into());
                };
                if length < 26 || at + length > list.len() {
                    tracing::warn!(
                        base,
                        at,
                        length,
                        list_len = list.len(),
                        "invalid NTFS $ATTRIBUTE_LIST entry bounds"
                    );
                    return Err(BAD.into());
                }
                let entry = &list[at..at + length];
                let kind = dword(entry, 0)?;
                if attr_list_entry_matches(entry, kind, kinds).inspect_err(|_| {
                    tracing::warn!(
                        base,
                        at,
                        kind,
                        length,
                        "invalid NTFS $ATTRIBUTE_LIST entry name"
                    );
                })? {
                    let reference = qword(entry, 16)? & 0x0000_ffff_ffff_ffff;
                    if seen.insert(reference) {
                        if extensions.len() >= MAX_EXTENSION_RECORDS {
                            tracing::warn!(
                                base,
                                extensions = extensions.len(),
                                list_len = list.len(),
                                "NTFS $ATTRIBUTE_LIST exceeds extension record limit"
                            );
                            return Err(BAD.into());
                        }
                        extensions.push(reference);
                    }
                }
                at += length;
            }
        }
        Ok(extensions)
    }

    fn for_each_record(
        &mut self,
        number: u64,
        kinds: &[u32],
        mut visit: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let record = self.record(number)?;
        let extensions = self.attribute_list_extensions(&record, number, kinds)?;
        visit(&record)?;
        for reference in extensions {
            let extension = self.record(reference)?;
            visit(&extension)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn pagefile(&mut self) -> Result<(u64, Vec<Run>), String> {
        self.file_extents(&["pagefile.sys"])
    }

    pub(super) fn file_extents(&mut self, path: &[&str]) -> Result<(u64, Vec<Run>), String> {
        if path.is_empty()
            || path.len() > MAX_PATH_DEPTH
            || path
                .iter()
                .any(|segment| segment.is_empty() || *segment == "." || *segment == "..")
        {
            return Err("Invalid pagefile path".into());
        }
        let mut current = ROOT_DIRECTORY_RECORD;
        let mut visited = HashSet::from([current]);
        for (index, segment) in path.iter().enumerate() {
            let Some(next) = self.lookup_in_directory(current, segment)? else {
                return Err(format!(
                    "{} was not found on the selected drive",
                    path.join("\\")
                ));
            };
            if index + 1 < path.len() && !visited.insert(next) {
                return Err(BAD.into());
            }
            current = next;
        }
        let mut data_runs = Vec::new();
        let mut size = 0;
        self.for_each_record(current, &[0x80], |record| {
            for attr in attributes(record)? {
                if attr.kind == 0x80 && attr.unnamed {
                    // File size is valid only in the extent whose LowestVcn is zero.
                    if qword(attr.bytes, 16)? == 0 {
                        size = qword(attr.bytes, 48)?;
                    }
                    data_runs.extend(attr.runs()?);
                }
            }
            Ok(())
        })?;
        normalize_runs(&mut data_runs)?;
        if data_runs.is_empty() || size == 0 {
            return Err("Pagefile data extents are unavailable".into());
        }
        Ok((size, data_runs))
    }

    fn lookup_in_directory(
        &mut self,
        dir_record: u64,
        target: &str,
    ) -> Result<Option<u64>, String> {
        let mut index_size = 4096;
        let mut saw_index_root = false;
        let mut allocation = Vec::new();
        let mut allocation_size = 0;
        let mut bitmap: Option<Zeroizing<Vec<u8>>> = None;
        let mut bitmap_runs = Vec::new();
        let mut bitmap_size = 0;
        let mut number = None;
        self.for_each_record(dir_record, &[0x90, 0xa0, 0xb0], |record| {
            for attr in attributes(record)? {
                if !matches!(attr.kind, 0x90 | 0xa0 | 0xb0)
                    || !attr.is_i30_or_unnamed().inspect_err(|_| {
                        tracing::warn!(
                            dir_record,
                            kind = attr.kind,
                            "invalid NTFS directory index attribute name"
                        );
                    })?
                {
                    continue;
                }
                if attr.kind == 0x90 {
                    saw_index_root = true;
                    let value = attr.resident().inspect_err(|_| {
                        tracing::warn!(dir_record, "invalid NTFS directory $INDEX_ROOT");
                    })?;
                    index_size = dword(value, 8)? as usize;
                    if number.is_none() {
                        number = lookup_index(value, 16, target).inspect_err(|_| {
                            tracing::warn!(
                                dir_record,
                                root_len = value.len(),
                                "invalid NTFS directory $INDEX_ROOT entries"
                            );
                        })?;
                    }
                } else if attr.kind == 0xa0 {
                    allocation.extend(attr.runs()?);
                    // Continuation extents do not carry a valid stream size.
                    if qword(attr.bytes, 16)? == 0 {
                        allocation_size = qword(attr.bytes, 48)?;
                    }
                } else if attr.kind == 0xb0 {
                    if attr.bytes[8] == 0 {
                        bitmap = Some(Zeroizing::new(
                            attr.resident()
                                .inspect_err(|_| {
                                    tracing::warn!(dir_record, "invalid NTFS directory $BITMAP");
                                })?
                                .to_vec(),
                        ));
                    } else {
                        bitmap_runs.extend(attr.runs()?);
                        if qword(attr.bytes, 16)? == 0 {
                            bitmap_size = qword(attr.bytes, 48)?;
                        }
                    }
                }
            }
            Ok(())
        })?;
        if !saw_index_root {
            return Ok(None);
        }
        normalize_runs(&mut allocation)?;
        if number.is_none() {
            if !(512..=65536).contains(&index_size) || allocation_size > LIMIT as u64 {
                tracing::warn!(
                    dir_record,
                    index_size,
                    allocation_size,
                    "unsupported NTFS directory index bounds"
                );
                return Err(BAD.into());
            }
            if bitmap.is_none() && bitmap_size > 0 && !bitmap_runs.is_empty() {
                normalize_runs(&mut bitmap_runs)?;
                bitmap = Some(self.read_runs(
                    &bitmap_runs,
                    0,
                    usize::try_from(bitmap_size).map_err(|_| BAD)?,
                )?);
            }
            let mut offset = 0;
            let mut invalid_index = false;
            while offset + index_size as u64 <= allocation_size {
                let block = (offset / index_size as u64) as usize;
                if let Some(bits) = bitmap.as_deref()
                    && bits
                        .get(block / 8)
                        .is_none_or(|b| b & (1 << (block % 8)) == 0)
                {
                    offset += index_size as u64;
                    continue;
                }
                let mut index = self.read_runs(&allocation, offset, index_size)?;
                offset += index_size as u64;
                if index.get(..4) != Some(b"INDX") || fixup(&mut index).is_err() {
                    invalid_index = true;
                    continue;
                }
                match lookup_index(&index, 24, target) {
                    Ok(found) => {
                        number = found;
                        if number.is_some() {
                            break;
                        }
                    }
                    Err(_) => {
                        invalid_index = true;
                    }
                }
            }
            // Unused blocks can be invalid; keep searching, but do not claim
            // the file is absent when the index could not be read completely.
            if number.is_none() && invalid_index {
                tracing::warn!(
                    dir_record,
                    index_size,
                    allocation_size,
                    has_bitmap = bitmap.is_some(),
                    "NTFS directory index scan encountered invalid blocks"
                );
                return Err(BAD.into());
            }
        }
        Ok(number)
    }
}

fn find_run(list: &[Run], vcn: u64) -> Option<&Run> {
    let index = list.partition_point(|r| r.vcn <= vcn);
    index
        .checked_sub(1)
        .and_then(|i| list.get(i))
        .filter(|r| vcn >= r.vcn && vcn - r.vcn < r.count)
}

fn names_equal(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

fn lookup_index(bytes: &[u8], header: usize, target: &str) -> Result<Option<u64>, String> {
    let mut at = header
        .checked_add(dword(bytes, header)? as usize)
        .ok_or(BAD)?;
    let end = header
        .checked_add(dword(bytes, header + 4)? as usize)
        .ok_or(BAD)?;
    if end > bytes.len() {
        return Err(BAD.into());
    }
    while at + 16 <= end {
        let length = word(bytes, at + 8)? as usize;
        let key_size = word(bytes, at + 10)? as usize;
        let flags = word(bytes, at + 12)?;
        if length < 16 || at + length > end || key_size > length - 16 {
            return Err(BAD.into());
        }
        let key = &bytes[at + 16..at + 16 + key_size];
        if key.len() >= 66 {
            let chars = usize::from(key[64]);
            if let Some(name) = key.get(66..66 + chars * 2) {
                let name = String::from_utf16_lossy(
                    &name
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .collect::<Vec<_>>(),
                );
                if names_equal(&name, target) {
                    return Ok(Some(qword(bytes, at)? & 0x0000_ffff_ffff_ffff));
                }
            }
        }
        if flags & 2 != 0 {
            break;
        }
        at += length;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reused_buffers_preserve_alignment_fragment_boundaries_and_sparse_runs() {
        let mut disk = vec![0; 8192];
        disk[512..1024].fill(7);
        disk[3072..3584].fill(9);
        let mut fs = Ntfs::scan_fixture(std::io::Cursor::new(disk));
        let runs = [
            Run {
                vcn: 0,
                lcn: Some(1),
                count: 1,
            },
            Run {
                vcn: 1,
                lcn: Some(6),
                count: 1,
            },
            Run {
                vcn: 2,
                lcn: None,
                count: 1,
            },
        ];
        let mut output = vec![42; 4096];
        let mut scratch = vec![42; 4096];
        assert_eq!(
            fs.read_runs_into(&runs, 508, 8, &mut output, &mut scratch)
                .unwrap(),
            &[7, 7, 7, 7, 9, 9, 9, 9]
        );
        assert_eq!(
            fs.read_runs_into(&runs, 1020, 8, &mut output, &mut scratch)
                .unwrap(),
            &[9, 9, 9, 9, 0, 0, 0, 0]
        );
        assert_eq!((output.len(), scratch.len()), (4096, 4096));
        assert_eq!(fs.read_at_into(513, 513, &mut scratch).unwrap().len(), 513);
        assert!(
            fs.read_runs_into(&runs, 1535, 2, &mut output, &mut scratch)
                .is_err()
        );
    }

    fn record(attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = vec![0; 1024];
        bytes[..4].copy_from_slice(b"FILE");
        bytes[4..6].copy_from_slice(&48u16.to_le_bytes());
        bytes[6..8].copy_from_slice(&3u16.to_le_bytes());
        bytes[20..22].copy_from_slice(&56u16.to_le_bytes());
        let mut at = 56;
        for attr in attrs {
            bytes[at..at + attr.len()].copy_from_slice(attr);
            at += attr.len();
        }
        bytes[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        for (i, tail) in [510, 1022].into_iter().enumerate() {
            let original = [bytes[tail], bytes[tail + 1]];
            bytes[50 + i * 2..52 + i * 2].copy_from_slice(&original);
            bytes[tail..tail + 2].copy_from_slice(&[0xab, 0xcd]);
        }
        bytes[48..50].copy_from_slice(&[0xab, 0xcd]);
        bytes
    }
    fn data_attr(runlist: &[u8], size: u64) -> Vec<u8> {
        let length = (64 + runlist.len()).div_ceil(8) * 8;
        let mut attr = vec![0; length];
        attr[..4].copy_from_slice(&0x80u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(length as u32).to_le_bytes());
        attr[8] = 1;
        attr[32..34].copy_from_slice(&64u16.to_le_bytes());
        attr[48..56].copy_from_slice(&size.to_le_bytes());
        attr[64..64 + runlist.len()].copy_from_slice(runlist);
        attr
    }

    fn attribute_list(entries: &[(u64, u64)]) -> Vec<u8> {
        let length = 24 + entries.len() * 32;
        let mut attr = vec![0; length];
        attr[..4].copy_from_slice(&0x20u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(length as u32).to_le_bytes());
        attr[16..20].copy_from_slice(&((length - 24) as u32).to_le_bytes());
        attr[20..22].copy_from_slice(&24u16.to_le_bytes());
        for (entry, &(vcn, number)) in attr[24..].as_chunks_mut::<32>().0.iter_mut().zip(entries) {
            entry[..4].copy_from_slice(&0x80u32.to_le_bytes());
            entry[4..6].copy_from_slice(&32u16.to_le_bytes());
            entry[8..16].copy_from_slice(&vcn.to_le_bytes());
            entry[16..24].copy_from_slice(&number.to_le_bytes());
        }
        attr
    }

    fn pagefile_disk() -> Vec<u8> {
        let mut disk = vec![0; 256 * 512];
        disk[3..11].copy_from_slice(b"NTFS    ");
        disk[11..13].copy_from_slice(&512u16.to_le_bytes());
        disk[13] = 1;
        disk[48..56].copy_from_slice(&8u64.to_le_bytes());
        disk[64] = (-10i8) as u8;
        disk[4096..5120].copy_from_slice(&record(&[data_attr(&[0x11, 64, 8, 0], 32768)]));
        let name: Vec<_> = "pagefile.sys"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let key_size = 66 + name.len();
        let entry_size = (16 + key_size).div_ceil(8) * 8;
        let mut index = vec![0; 32 + entry_size + 16];
        index[8..12].copy_from_slice(&4096u32.to_le_bytes());
        index[16..20].copy_from_slice(&16u32.to_le_bytes());
        let index_length = (index.len() - 16) as u32;
        index[20..24].copy_from_slice(&index_length.to_le_bytes());
        index[32..40].copy_from_slice(&9u64.to_le_bytes());
        index[40..42].copy_from_slice(&(entry_size as u16).to_le_bytes());
        index[42..44].copy_from_slice(&(key_size as u16).to_le_bytes());
        index[48 + 64] = (name.len() / 2) as u8;
        index[48 + 66..48 + key_size].copy_from_slice(&name);
        index[32 + entry_size + 8..32 + entry_size + 10].copy_from_slice(&16u16.to_le_bytes());
        index[32 + entry_size + 12] = 2;
        let length = 24 + index.len();
        let mut attr = vec![0; length];
        attr[..4].copy_from_slice(&0x90u32.to_le_bytes());
        attr[4..8].copy_from_slice(&(length as u32).to_le_bytes());
        attr[16..20].copy_from_slice(&(index.len() as u32).to_le_bytes());
        attr[20..22].copy_from_slice(&24u16.to_le_bytes());
        attr[24..].copy_from_slice(&index);
        disk[4096 + 5 * 1024..4096 + 6 * 1024].copy_from_slice(&record(&[attr]));
        disk[4096 + 9 * 1024..4096 + 10 * 1024]
            .copy_from_slice(&record(&[data_attr(&[0x11, 1, 100, 0x11, 1, 30, 0], 1024)]));
        disk[100 * 512..101 * 512].fill(1);
        disk[130 * 512..131 * 512].fill(2);
        disk
    }

    fn resident_attr(kind: u32, name: &str, value: &[u8]) -> Vec<u8> {
        let name: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let offset = (24 + name.len()).div_ceil(8) * 8;
        let length = (offset + value.len()).div_ceil(8) * 8;
        let mut attr = vec![0; length];
        attr[..4].copy_from_slice(&kind.to_le_bytes());
        attr[4..8].copy_from_slice(&(length as u32).to_le_bytes());
        attr[9] = (name.len() / 2) as u8;
        attr[10..12].copy_from_slice(&24u16.to_le_bytes());
        attr[16..20].copy_from_slice(&(value.len() as u32).to_le_bytes());
        attr[20..22].copy_from_slice(&(offset as u16).to_le_bytes());
        attr[24..24 + name.len()].copy_from_slice(&name);
        attr[offset..offset + value.len()].copy_from_slice(value);
        attr
    }

    fn indexed_pagefile_disk(allocation_records: &[u64], nonresident_list: bool) -> Vec<u8> {
        let mut disk = pagefile_disk();
        let mut root_index = vec![0; 56];
        root_index[..4].copy_from_slice(&0x30u32.to_le_bytes());
        root_index[4..8].copy_from_slice(&1u32.to_le_bytes());
        root_index[8..12].copy_from_slice(&512u32.to_le_bytes());
        root_index[12] = 1;
        root_index[16..20].copy_from_slice(&16u32.to_le_bytes());
        root_index[20..24].copy_from_slice(&40u32.to_le_bytes());
        root_index[24..28].copy_from_slice(&40u32.to_le_bytes());
        root_index[28] = 1;
        root_index[40..42].copy_from_slice(&24u16.to_le_bytes());
        root_index[44] = 3;
        let mut root_attrs = vec![resident_attr(0x90, "$I30", &root_index)];
        let mut list = Vec::new();
        let name: Vec<_> = "$I30".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for (vcn, &number) in allocation_records.iter().enumerate() {
            let mut entry = vec![0; 40];
            entry[..4].copy_from_slice(&0xa0u32.to_le_bytes());
            entry[4..6].copy_from_slice(&40u16.to_le_bytes());
            entry[6] = 4;
            entry[7] = 26;
            entry[8..16].copy_from_slice(&(vcn as u64).to_le_bytes());
            entry[16..24].copy_from_slice(&number.to_le_bytes());
            entry[26..34].copy_from_slice(&name);
            list.extend(entry);

            let mut allocation = vec![0; 80];
            allocation[..4].copy_from_slice(&0xa0u32.to_le_bytes());
            allocation[4..8].copy_from_slice(&80u32.to_le_bytes());
            allocation[8] = 1;
            allocation[9] = 4;
            allocation[10..12].copy_from_slice(&64u16.to_le_bytes());
            allocation[16..24].copy_from_slice(&(vcn as u64).to_le_bytes());
            allocation[24..32].copy_from_slice(&(vcn as u64).to_le_bytes());
            allocation[32..34].copy_from_slice(&72u16.to_le_bytes());
            let size = if vcn == 0 {
                allocation_records.len() as u64 * 512
            } else {
                u64::MAX
            };
            for at in [40, 48, 56] {
                allocation[at..at + 8].copy_from_slice(&size.to_le_bytes());
            }
            allocation[64..72].copy_from_slice(&name);
            allocation[72..77].copy_from_slice(&[0x21, 1, 140 + vcn as u8, 0, 0]);
            if number == 5 {
                root_attrs.push(allocation);
            } else {
                let mut extension = record(&[allocation]);
                extension[32..40].copy_from_slice(&5u64.to_le_bytes());
                let offset = 4096 + number as usize * 1024;
                disk[offset..offset + 1024].copy_from_slice(&extension);
            }

            let mut index = vec![0; 512];
            index[..4].copy_from_slice(b"INDX");
            index[4..6].copy_from_slice(&40u16.to_le_bytes());
            index[6..8].copy_from_slice(&2u16.to_le_bytes());
            index[16..24].copy_from_slice(&(vcn as u64).to_le_bytes());
            index[24..28].copy_from_slice(&24u32.to_le_bytes());
            index[32..36].copy_from_slice(&488u32.to_le_bytes());
            if vcn + 1 < allocation_records.len() {
                index[28..32].copy_from_slice(&48u32.to_le_bytes());
                index[36] = 1;
                index[56..58].copy_from_slice(&24u16.to_le_bytes());
                index[60] = 3;
                index[64..72].copy_from_slice(&(vcn as u64 + 1).to_le_bytes());
            } else {
                let filename: Vec<_> = "pagefile.sys"
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect();
                let key_size = 66 + filename.len();
                let entry_size = (16 + key_size).div_ceil(8) * 8;
                index[28..32].copy_from_slice(&((24 + entry_size + 16) as u32).to_le_bytes());
                index[48..56].copy_from_slice(&9u64.to_le_bytes());
                index[56..58].copy_from_slice(&(entry_size as u16).to_le_bytes());
                index[58..60].copy_from_slice(&(key_size as u16).to_le_bytes());
                index[64..72].copy_from_slice(&5u64.to_le_bytes());
                index[128] = (filename.len() / 2) as u8;
                index[129] = 3;
                index[130..130 + filename.len()].copy_from_slice(&filename);
                index[48 + entry_size + 8..48 + entry_size + 10]
                    .copy_from_slice(&16u16.to_le_bytes());
                index[48 + entry_size + 12] = 2;
            }
            index[40..44].copy_from_slice(&[0xab, 0xcd, 0, 0]);
            index[510..512].copy_from_slice(&[0xab, 0xcd]);
            let offset = (140 + vcn) * 512;
            disk[offset..offset + 512].copy_from_slice(&index);
        }
        let list_attr = if nonresident_list {
            disk[160 * 512..160 * 512 + list.len()].copy_from_slice(&list);
            let mut attr = data_attr(&[0x21, 1, 160, 0, 0], list.len() as u64);
            attr[..4].copy_from_slice(&0x20u32.to_le_bytes());
            attr
        } else {
            resident_attr(0x20, "", &list)
        };
        root_attrs.insert(0, list_attr);
        root_attrs.push(resident_attr(
            0xb0,
            "$I30",
            &[(1 << allocation_records.len()) - 1],
        ));
        disk[4096 + 5 * 1024..4096 + 6 * 1024].copy_from_slice(&record(&root_attrs));
        disk
    }

    #[test]
    fn discovers_pagefile_through_root_directory_extensions() {
        for records in [&[5][..], &[10], &[5, 10], &[10, 5]] {
            for nonresident_list in [false, true] {
                let disk = indexed_pagefile_disk(records, nonresident_list);
                let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
                let (size, extents) = ntfs.pagefile().unwrap_or_else(|error| {
                    panic!("records={records:?}, nonresident_list={nonresident_list}: {error}")
                });
                assert_eq!(size, 1024);
                assert_eq!(
                    &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
                    &[1, 1, 1, 1, 2, 2, 2, 2]
                );
            }
        }
    }

    #[test]
    fn invalid_directory_indexes_are_not_reported_as_missing_files() {
        for offset in [0, 510] {
            let mut disk = indexed_pagefile_disk(&[5], false);
            disk[140 * 512 + offset] ^= 1;
            let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
            assert_eq!(ntfs.pagefile().unwrap_err(), BAD);
        }
    }

    #[test]
    fn absent_pagefile_in_valid_directory_is_reported_as_missing() {
        let mut disk = indexed_pagefile_disk(&[5], false);
        disk[140 * 512 + 130] = b'x';
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(
            ntfs.pagefile().unwrap_err(),
            "pagefile.sys was not found on the selected drive"
        );
    }

    #[test]
    fn directory_scan_can_find_pagefile_after_an_unused_index_block() {
        let mut disk = indexed_pagefile_disk(&[5, 10], false);
        disk[140 * 512..141 * 512].fill(0);
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(ntfs.pagefile().unwrap().0, 1024);
    }

    #[test]
    fn discovers_and_reads_fragmented_pagefile_from_ntfs_metadata() {
        let mut ntfs = Ntfs::new(std::io::Cursor::new(pagefile_disk())).unwrap();
        let (size, extents) = ntfs.pagefile().unwrap();
        assert_eq!(size, 1024);
        assert_eq!(extents.len(), 2);
        let mut output = Vec::new();
        let mut scratch = Vec::new();
        let direct = ntfs
            .read_runs_into(&extents, 10, 20, &mut output, &mut scratch)
            .unwrap();
        assert_eq!(direct, &[1; 20]);
        let direct_address = direct.as_ptr();
        assert_eq!(
            output.capacity(),
            0,
            "contiguous reads must not allocate a second buffer"
        );
        assert!(direct_address >= scratch.as_ptr());
        assert!(direct_address < scratch.as_ptr().wrapping_add(scratch.len()));
        assert_eq!(
            &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
            &[1, 1, 1, 1, 2, 2, 2, 2]
        );
    }

    #[test]
    fn discovers_pagefile_when_data_starts_in_an_extension_record() {
        let mut disk = pagefile_disk();
        disk.copy_within(4096 + 9 * 1024..4096 + 10 * 1024, 4096 + 10 * 1024);
        disk[4096 + 9 * 1024..4096 + 10 * 1024]
            .copy_from_slice(&record(&[attribute_list(&[(0, 10)])]));
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        let (size, extents) = ntfs.pagefile().unwrap();
        assert_eq!(size, 1024);
        assert_eq!(extents.len(), 2);
        assert_eq!(
            &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
            &[1, 1, 1, 1, 2, 2, 2, 2]
        );
    }

    #[test]
    fn pagefile_discovery_does_not_read_unrelated_named_streams() {
        let mut disk = pagefile_disk();
        let mut list = attribute_list(&[(0, 31)]);
        list[30] = 1;
        list[31] = 26;
        list[50..52].copy_from_slice(&(b'x' as u16).to_le_bytes());
        // Record 31 is deliberately unreadable; the named stream is irrelevant.
        disk[4096 + 9 * 1024..4096 + 10 * 1024].copy_from_slice(&record(&[
            data_attr(&[0x11, 1, 100, 0x11, 1, 30, 0], 1024),
            list,
        ]));
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(ntfs.pagefile().unwrap().0, 1024);
    }

    #[test]
    fn pagefile_size_ignores_continuation_extent_headers() {
        for first_in_base in [true, false] {
            let mut disk = pagefile_disk();
            let first = data_attr(&[0x11, 1, 100, 0], 1024);
            let mut continuation = data_attr(&[0x21, 1, 130, 0, 0], u64::MAX);
            continuation[16..24].copy_from_slice(&1u64.to_le_bytes());
            continuation[24..32].copy_from_slice(&1u64.to_le_bytes());
            let (base, extension, entries) = if first_in_base {
                (first, continuation, [(0, 9), (1, 10)])
            } else {
                (continuation, first, [(0, 10), (1, 9)])
            };
            disk[4096 + 9 * 1024..4096 + 10 * 1024]
                .copy_from_slice(&record(&[base, attribute_list(&entries)]));
            disk[4096 + 10 * 1024..4096 + 11 * 1024].copy_from_slice(&record(&[extension]));
            let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
            let (size, extents) = ntfs.pagefile().unwrap();
            assert_eq!(size, 1024, "first_in_base={first_in_base}");
            assert_eq!(
                &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
                &[1, 1, 1, 1, 2, 2, 2, 2]
            );
        }
    }

    #[test]
    fn runlists_handle_negative_deltas_sparse_runs_and_truncation() {
        let data = [0x11, 3, 100, 0x11, 2, 0xf6, 0x01, 4, 0];
        assert_eq!(
            runs(&data, 7).unwrap(),
            vec![
                Run {
                    vcn: 7,
                    lcn: Some(100),
                    count: 3
                },
                Run {
                    vcn: 10,
                    lcn: Some(90),
                    count: 2
                },
                Run {
                    vcn: 12,
                    lcn: None,
                    count: 4
                }
            ]
        );
        assert!(runs(&[0x11, 1], 0).is_err());
        assert!(runs(&[0x99], 0).is_err());
    }
    #[test]
    fn torn_file_records_are_rejected() {
        let mut data = vec![0; 1024];
        data[4..6].copy_from_slice(&48u16.to_le_bytes());
        data[6..8].copy_from_slice(&3u16.to_le_bytes());
        data[48..54].copy_from_slice(&[9, 9, 1, 2, 3, 4]);
        data[510..512].copy_from_slice(&[9, 9]);
        assert!(fixup(&mut data.clone()).is_err());
        data[1022..1024].copy_from_slice(&[9, 9]);
        fixup(&mut data).unwrap();
        assert_eq!(&data[510..512], &[1, 2]);
        assert_eq!(&data[1022..1024], &[3, 4]);
    }

    #[test]
    fn supports_4kn_sectors_with_512_byte_fixup_stride() {
        let mut disk = pagefile_disk();
        disk[11..13].copy_from_slice(&4096u16.to_le_bytes());
        disk[13] = 1;
        disk[48..56].copy_from_slice(&1u64.to_le_bytes());
        disk[4096..5120].copy_from_slice(&record(&[data_attr(&[0x11, 8, 1, 0], 32768)]));
        disk[4096 + 9 * 1024..4096 + 10 * 1024]
            .copy_from_slice(&record(&[data_attr(&[0x11, 1, 20, 0x11, 1, 4, 0], 1024)]));
        disk.resize(32 * 4096, 0);
        disk[20 * 4096..21 * 4096].fill(3);
        disk[24 * 4096..25 * 4096].fill(4);
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(ntfs.sector, 4096);
        assert_eq!(ntfs.cluster, 4096);
        let (size, extents) = ntfs.pagefile().unwrap();
        assert_eq!(size, 1024);
        assert_eq!(
            &ntfs.read_runs(&extents, 4092, 8).unwrap()[..],
            &[3, 3, 3, 3, 4, 4, 4, 4]
        );
    }

    #[test]
    fn decodes_large_cluster_sizes_and_rejects_invalid_values() {
        assert_eq!(decode_cluster_size(512, 0x80), Some(64 * 1024));
        assert_eq!(decode_cluster_size(512, 0xF8), Some(128 * 1024));
        assert_eq!(decode_cluster_size(512, 0xF4), Some(2 * 1024 * 1024));
        assert_eq!(decode_cluster_size(4096, 0xF8), Some(1024 * 1024));
        for (sector, raw) in [(512, 0), (512, 3), (512, 0x81), (512, 0xF3), (4096, 0xF4)] {
            assert_eq!(decode_cluster_size(sector, raw), None);
        }
    }

    #[test]
    fn absent_pagefile_ignores_unallocated_index_blocks_via_bitmap() {
        let mut disk = indexed_pagefile_disk(&[5, 10], false);
        let mut root = disk[4096 + 5 * 1024..4096 + 6 * 1024].to_vec();
        fixup(&mut root).unwrap();
        let bmp = attributes(&root)
            .unwrap()
            .into_iter()
            .find(|a| a.kind == 0xb0)
            .unwrap();
        let at = (bmp.bytes.as_ptr() as usize - root.as_ptr() as usize)
            + word(bmp.bytes, 20).unwrap() as usize;
        disk[4096 + 5 * 1024 + at] = 0b10;
        disk[140 * 512..141 * 512].fill(0);
        disk[141 * 512 + 130] = b'x';
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(
            ntfs.pagefile().unwrap_err(),
            "pagefile.sys was not found on the selected drive"
        );
    }

    #[test]
    fn discovers_pagefile_when_mft_uses_attribute_list_extensions() {
        let mut disk = pagefile_disk();
        let first = data_attr(&[0x11, 16, 8, 0], 32768);
        let mut continuation = data_attr(&[0x11, 48, 24, 0], u64::MAX);
        continuation[16..24].copy_from_slice(&16u64.to_le_bytes());
        continuation[24..32].copy_from_slice(&63u64.to_le_bytes());
        disk[4096..5120].copy_from_slice(&record(&[first, attribute_list(&[(0, 0), (16, 6)])]));
        disk[4096 + 6 * 1024..4096 + 7 * 1024].copy_from_slice(&record(&[continuation]));
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        let (size, extents) = ntfs.pagefile().unwrap();
        assert_eq!(size, 1024);
        assert_eq!(
            &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
            &[1, 1, 1, 1, 2, 2, 2, 2]
        );
    }

    #[test]
    fn discovers_pagefile_across_many_extension_records_and_coalesces_adjacent_runs() {
        let mut disk = pagefile_disk();
        disk.resize(320 * 512, 0);
        // Expand $MFT (record 0) to 160 clusters (80 MFT records) so records 10..74 exist.
        disk[4096..5120].copy_from_slice(&record(&[data_attr(&[0x12, 160, 0, 8, 0], 160 * 512)]));
        let ext_count = 64u64;
        let total_size = ext_count * 512;
        let mut entries = Vec::with_capacity(ext_count as usize);
        for vcn in 0..ext_count {
            let rec_no = 10 + vcn;
            // Consecutive even/odd VCN pairs are physically adjacent; pairs are separated by 1 cluster.
            let lcn = 200 + (vcn / 2) * 3 + (vcn % 2);
            let mut runlist = vec![0x21, 1];
            runlist.extend_from_slice(&(lcn as u16).to_le_bytes());
            runlist.push(0);
            let mut ext_data = data_attr(&runlist, if vcn == 0 { total_size } else { u64::MAX });
            ext_data[16..24].copy_from_slice(&vcn.to_le_bytes());
            ext_data[24..32].copy_from_slice(&vcn.to_le_bytes());
            let rec_offset = 4096 + rec_no as usize * 1024;
            disk[rec_offset..rec_offset + 1024].copy_from_slice(&record(&[ext_data]));
            let cluster_offset = lcn as usize * 512;
            disk[cluster_offset..cluster_offset + 512].fill((vcn as u8) + 1);
            entries.push((vcn, rec_no));
        }
        let raw_list = &attribute_list(&entries)[24..];
        disk[300 * 512..300 * 512 + raw_list.len()].copy_from_slice(raw_list);
        let mut nonres_list = data_attr(&[0x21, 4, 44, 1, 0], raw_list.len() as u64);
        nonres_list[..4].copy_from_slice(&0x20u32.to_le_bytes());
        disk[4096 + 9 * 1024..4096 + 10 * 1024].copy_from_slice(&record(&[nonres_list]));

        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        let (size, extents) = ntfs.pagefile().unwrap();
        assert_eq!(size, total_size);
        assert_eq!(extents.len(), 32);
        assert_eq!(
            &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
            &[1, 1, 1, 1, 2, 2, 2, 2]
        );
        assert_eq!(
            &ntfs.read_runs(&extents, 1020, 8).unwrap()[..],
            &[2, 2, 2, 2, 3, 3, 3, 3]
        );
        assert_eq!(
            &ntfs.read_runs(&extents, 63 * 512, 4).unwrap()[..],
            &[64, 64, 64, 64]
        );
    }

    #[test]
    fn attributes_accept_trailing_4_byte_end_marker_and_root_ignores_non_i30_indexes() {
        let mut packed = vec![0u8; 1024];
        packed[20..22].copy_from_slice(&52u16.to_le_bytes());
        packed[52..56].copy_from_slice(&0x10u32.to_le_bytes());
        packed[56..60].copy_from_slice(&968u32.to_le_bytes());
        packed[52 + 20..52 + 22].copy_from_slice(&24u16.to_le_bytes());
        packed[1020..1024].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(attributes(&packed).unwrap().len(), 1);

        let mut disk = indexed_pagefile_disk(&[5], false);
        let mut root = disk[4096 + 5 * 1024..4096 + 6 * 1024].to_vec();
        fixup(&mut root).unwrap();
        let mut kept: Vec<Vec<u8>> = attributes(&root)
            .unwrap()
            .into_iter()
            .map(|a| a.bytes.to_vec())
            .collect();
        // Unrelated $INDEX_ROOT and $BITMAP named "$O" with invalid index payload must be ignored.
        kept.insert(0, resident_attr(0x90, "$O", &[0xff; 32]));
        kept.push(resident_attr(0xb0, "$O", &[0]));
        disk[4096 + 5 * 1024..4096 + 6 * 1024].copy_from_slice(&record(&kept));
        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(ntfs.pagefile().unwrap().0, 1024);

        let mut overlapping = vec![
            Run {
                vcn: 0,
                lcn: Some(10),
                count: 4,
            },
            Run {
                vcn: 3,
                lcn: Some(20),
                count: 2,
            },
        ];
        assert_eq!(normalize_runs(&mut overlapping).unwrap_err(), BAD);
    }

    #[test]
    fn discovers_pagefile_inside_nested_subdirectories() {
        fn index_root_attr(entry_name: &str, entry_record: u64) -> Vec<u8> {
            let name: Vec<_> = entry_name
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            let key_size = 66 + name.len();
            let entry_size = (16 + key_size).div_ceil(8) * 8;
            let mut index = vec![0; 32 + entry_size + 16];
            index[8..12].copy_from_slice(&4096u32.to_le_bytes());
            index[16..20].copy_from_slice(&16u32.to_le_bytes());
            let index_length = (index.len() - 16) as u32;
            index[20..24].copy_from_slice(&index_length.to_le_bytes());
            index[32..40].copy_from_slice(&entry_record.to_le_bytes());
            index[40..42].copy_from_slice(&(entry_size as u16).to_le_bytes());
            index[42..44].copy_from_slice(&(key_size as u16).to_le_bytes());
            index[48 + 64] = (name.len() / 2) as u8;
            index[48 + 66..48 + key_size].copy_from_slice(&name);
            index[32 + entry_size + 8..32 + entry_size + 10].copy_from_slice(&16u16.to_le_bytes());
            index[32 + entry_size + 12] = 2;
            resident_attr(0x90, "$I30", &index)
        }

        let mut disk = pagefile_disk();
        // Root (5) -> "分页文件" (10) -> "Swap" (11) -> "pagefile.sys" (9)
        disk[4096 + 5 * 1024..4096 + 6 * 1024]
            .copy_from_slice(&record(&[index_root_attr("分页文件", 10)]));
        disk[4096 + 10 * 1024..4096 + 11 * 1024]
            .copy_from_slice(&record(&[index_root_attr("Swap", 11)]));
        disk[4096 + 11 * 1024..4096 + 12 * 1024]
            .copy_from_slice(&record(&[index_root_attr("pagefile.sys", 9)]));

        let mut ntfs = Ntfs::new(std::io::Cursor::new(disk)).unwrap();
        assert_eq!(
            ntfs.pagefile().unwrap_err(),
            "pagefile.sys was not found on the selected drive"
        );
        let (size, extents) = ntfs
            .file_extents(&["分页文件", "swap", "PAGEFILE.SYS"])
            .unwrap();
        assert_eq!(size, 1024);
        assert_eq!(
            &ntfs.read_runs(&extents, 508, 8).unwrap()[..],
            &[1, 1, 1, 1, 2, 2, 2, 2]
        );
        assert!(
            ntfs.file_extents(&["分页文件", "Swap", "pagefile.sys", "extra"])
                .is_err()
        );
        assert!(ntfs.file_extents(&["..", "pagefile.sys"]).is_err());
    }
}
