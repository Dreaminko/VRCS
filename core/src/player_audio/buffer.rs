const RING_CAPACITY: usize = 64;
const RING_MASK: usize = RING_CAPACITY - 1;

/// USpeak indices wrap at 16 bits. Only a bounded forward window is accepted.
pub(super) struct JitterBuffer {
    next: u16,
    slots: [Option<(u16, Vec<u8>)>; RING_CAPACITY],
    len: usize,
    pub reset: bool,
}
impl JitterBuffer {
    pub(super) fn new(sequence: u16) -> Self {
        Self {
            next: sequence,
            slots: std::array::from_fn(|_| None),
            len: 0,
            reset: false,
        }
    }
    fn clear(&mut self) {
        self.slots.fill(None);
        self.len = 0;
    }
    pub(super) fn push(&mut self, sequence: u16, bytes: Vec<u8>) -> bool {
        let distance = sequence.wrapping_sub(self.next) as i16;
        if distance < 0 {
            return false;
        }
        if distance > 50 {
            self.clear();
            self.next = sequence;
            self.reset = true;
        }
        let slot_index = usize::from(sequence) & RING_MASK;
        if self.slots[slot_index].is_some() || self.len >= 32 {
            return false;
        }
        self.slots[slot_index] = Some((sequence, bytes));
        self.len += 1;
        true
    }
    pub(super) fn pop(&mut self) -> Option<Vec<u8>> {
        if self.len == 0 {
            return None;
        }
        let slot_index = usize::from(self.next) & RING_MASK;
        let packet = match &self.slots[slot_index] {
            Some((seq, _)) if *seq == self.next => {
                self.len -= 1;
                self.slots[slot_index].take().map(|(_, bytes)| bytes)
            }
            _ => None,
        };
        self.next = self.next.wrapping_add(1);
        packet
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(super) fn resume_after_idle(&mut self, sequence: u16) {
        if self.len == 0 && sequence.wrapping_sub(self.next) as i16 >= 0 {
            self.next = sequence;
            self.reset = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reorders_without_replaying_duplicates_or_resetting_on_old_packets() {
        let mut buffer = JitterBuffer::new(100);
        for index in [100, 102, 101] {
            assert!(buffer.push(index, vec![index as u8]));
        }
        assert!(!buffer.push(102, vec![102]));
        for index in [100, 101, 102] {
            assert_eq!(buffer.pop(), Some(vec![index]));
        }
        assert!(!buffer.push(101, vec![101]));
        assert!(!buffer.reset);
    }
    #[test]
    fn wrap_loss_and_dtx_are_bounded() {
        let mut buffer = JitterBuffer::new(65535);
        buffer.push(0, vec![2]);
        assert_eq!(buffer.pop(), None);
        assert_eq!(buffer.pop(), Some(vec![2]));
        assert!(buffer.push(400, vec![3]));
        assert!(buffer.reset);
        assert_eq!(buffer.pop(), Some(vec![3]));
    }
    #[test]
    fn enforces_32_packet_capacity_across_u16_wraparound() {
        let mut buffer = JitterBuffer::new(65520);
        for offset in 0..32u16 {
            let seq = 65520u16.wrapping_add(offset);
            assert!(buffer.push(seq, vec![offset as u8]));
        }
        // 33rd packet within window is rejected at capacity.
        assert!(!buffer.push(65520u16.wrapping_add(32), vec![32]));
        // Popping one frees capacity for the next sequence.
        assert_eq!(buffer.pop(), Some(vec![0]));
        assert!(buffer.push(65520u16.wrapping_add(32), vec![32]));
        for offset in 1..=32u16 {
            assert_eq!(buffer.pop(), Some(vec![offset as u8]));
        }
        assert_eq!(buffer.pop(), None);
    }
}
