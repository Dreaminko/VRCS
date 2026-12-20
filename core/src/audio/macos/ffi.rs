//! Low-level Core Audio, AudioToolbox (AUHAL), and Process Tap FFI bindings.

#![allow(non_upper_case_globals, non_snake_case, clippy::too_many_arguments)]

use std::ffi::c_void;
use std::ptr;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFMutableDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation_sys::base::OSStatus;
use core_foundation_sys::dictionary::CFDictionaryRef;
use core_foundation_sys::string::CFStringRef;
use objc2::msg_send;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::{NSArray, NSNumber, NSString};

use super::super::AudioError;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

pub(super) const fn fourcc(bytes: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*bytes)
}

pub(super) type AudioObjectID = u32;
pub(super) type AudioObjectPropertySelector = u32;
pub(super) type AudioObjectPropertyScope = u32;
pub(super) type AudioObjectPropertyElement = u32;
pub(super) type AudioDeviceIOProcID = *mut c_void;
pub(super) type AudioComponent = *mut c_void;
pub(super) type AudioUnit = *mut c_void;

pub(super) const kAudioObjectUnknown: AudioObjectID = 0;
pub(super) const kAudioObjectSystemObject: AudioObjectID = 1;

pub(super) const kAudioObjectPropertyScopeGlobal: AudioObjectPropertyScope = fourcc(b"glob");
pub(super) const kAudioObjectPropertyScopeInput: AudioObjectPropertyScope = fourcc(b"inpt");
pub(super) const kAudioObjectPropertyScopeOutput: AudioObjectPropertyScope = fourcc(b"outp");
pub(super) const kAudioObjectPropertyElementMain: AudioObjectPropertyElement = 0;

pub(super) const kAudioObjectPropertyName: AudioObjectPropertySelector = fourcc(b"lnam");
pub(super) const kAudioHardwarePropertyDevices: AudioObjectPropertySelector = fourcc(b"dev#");
pub(super) const kAudioHardwarePropertyDefaultInputDevice: AudioObjectPropertySelector =
    fourcc(b"dIn ");
pub(super) const kAudioHardwarePropertyDefaultOutputDevice: AudioObjectPropertySelector =
    fourcc(b"dOut");
pub(super) const kAudioHardwarePropertyProcessObjectList: AudioObjectPropertySelector =
    fourcc(b"prs#");
pub(super) const kAudioHardwarePropertyTranslatePIDToProcessObject: AudioObjectPropertySelector =
    fourcc(b"id2p");

pub(super) const kAudioProcessPropertyPID: AudioObjectPropertySelector = fourcc(b"ppid");
pub(super) const kAudioProcessPropertyIsRunningOutput: AudioObjectPropertySelector =
    fourcc(b"piro");

pub(super) const kAudioDevicePropertyDeviceUID: AudioObjectPropertySelector = fourcc(b"uid ");
pub(super) const kAudioDevicePropertyDeviceIsAlive: AudioObjectPropertySelector = fourcc(b"livn");
pub(super) const kAudioDevicePropertyNominalSampleRate: AudioObjectPropertySelector =
    fourcc(b"nsrt");
pub(super) const kAudioDevicePropertyStreamConfiguration: AudioObjectPropertySelector =
    fourcc(b"slay");
pub(super) const kAudioDevicePropertyStreamFormat: AudioObjectPropertySelector = fourcc(b"sfmt");

pub(super) const kAudioTapPropertyUID: AudioObjectPropertySelector = fourcc(b"tuid");
pub(super) const kAudioTapPropertyFormat: AudioObjectPropertySelector = fourcc(b"tfmt");

pub(super) const kAudioFormatLinearPCM: u32 = fourcc(b"lpcm");
pub(super) const kAudioFormatFlagIsFloat: u32 = 1 << 0;
pub(super) const kAudioFormatFlagIsBigEndian: u32 = 1 << 1;
pub(super) const kAudioFormatFlagIsSignedInteger: u32 = 1 << 2;
pub(super) const kAudioFormatFlagIsPacked: u32 = 1 << 3;
pub(super) const kAudioFormatFlagIsNonInterleaved: u32 = 1 << 5;

pub(super) const kAudioUnitType_Output: u32 = fourcc(b"auou");
pub(super) const kAudioUnitSubType_HALOutput: u32 = fourcc(b"ahal");
pub(super) const kAudioUnitManufacturer_Apple: u32 = fourcc(b"appl");

pub(super) const kAudioUnitScope_Global: u32 = 0;
pub(super) const kAudioUnitScope_Input: u32 = 1;
pub(super) const kAudioUnitScope_Output: u32 = 2;

pub(super) const kAudioUnitProperty_StreamFormat: u32 = 8;
pub(super) const kAudioUnitProperty_MaximumFramesPerSlice: u32 = 14;
pub(super) const kAudioUnitProperty_ShouldAllocateBuffer: u32 = 51;
pub(super) const kAudioOutputUnitProperty_CurrentDevice: u32 = 2000;
pub(super) const kAudioOutputUnitProperty_EnableIO: u32 = 2003;
pub(super) const kAudioOutputUnitProperty_SetInputCallback: u32 = 2005;

pub(super) const kAudioHardwareUnimplementedError: OSStatus = fourcc(b"unim") as i32;
pub(super) const kAudioHardwareIllegalOperationError: OSStatus = fourcc(b"nope") as i32;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct AudioObjectPropertyAddress {
    pub mSelector: AudioObjectPropertySelector,
    pub mScope: AudioObjectPropertyScope,
    pub mElement: AudioObjectPropertyElement,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AudioStreamBasicDescription {
    pub mSampleRate: f64,
    pub mFormatID: u32,
    pub mFormatFlags: u32,
    pub mBytesPerPacket: u32,
    pub mFramesPerPacket: u32,
    pub mBytesPerFrame: u32,
    pub mChannelsPerFrame: u32,
    pub mBitsPerChannel: u32,
    pub mReserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct AudioBuffer {
    pub mNumberChannels: u32,
    pub mDataByteSize: u32,
    pub mData: *mut c_void,
}

#[repr(C)]
pub(super) struct AudioBufferList {
    pub mNumberBuffers: u32,
    pub mBuffers: [AudioBuffer; 1],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SMPTETime {
    pub mSubframes: i16,
    pub mSubframeDivisor: i16,
    pub mCounter: u32,
    pub mType: u32,
    pub mFlags: u32,
    pub mHours: i16,
    pub mMinutes: i16,
    pub mSeconds: i16,
    pub mFrames: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AudioTimeStamp {
    pub mSampleTime: f64,
    pub mHostTime: u64,
    pub mRateScalar: f64,
    pub mWordClockTime: u64,
    pub mSMPTETime: SMPTETime,
    pub mFlags: u32,
    pub mReserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct AudioComponentDescription {
    pub componentType: u32,
    pub componentSubType: u32,
    pub componentManufacturer: u32,
    pub componentFlags: u32,
    pub componentFlagsMask: u32,
}

pub(super) type AURenderCallback = unsafe extern "C" fn(
    inRefCon: *mut c_void,
    ioActionFlags: *mut u32,
    inTimeStamp: *const AudioTimeStamp,
    inBusNumber: u32,
    inNumberFrames: u32,
    ioData: *mut AudioBufferList,
) -> OSStatus;

#[repr(C)]
pub(super) struct AURenderCallbackStruct {
    pub inputProc: Option<AURenderCallback>,
    pub inputProcRefCon: *mut c_void,
}

pub(super) type AudioObjectPropertyListenerProc = unsafe extern "C" fn(
    inObjectID: AudioObjectID,
    inNumberAddresses: u32,
    inAddresses: *const AudioObjectPropertyAddress,
    inClientData: *mut c_void,
) -> OSStatus;

pub(super) type AudioDeviceIOProc = unsafe extern "C" fn(
    inDevice: AudioObjectID,
    inNow: *const AudioTimeStamp,
    inInputData: *const AudioBufferList,
    inInputTime: *const AudioTimeStamp,
    outOutputData: *mut AudioBufferList,
    inOutputTime: *const AudioTimeStamp,
    inClientData: *mut c_void,
) -> OSStatus;

unsafe extern "C" {
    pub(super) fn AudioObjectGetPropertyDataSize(
        inObjectID: AudioObjectID,
        inAddress: *const AudioObjectPropertyAddress,
        inQualifierDataSize: u32,
        inQualifierData: *const c_void,
        outDataSize: *mut u32,
    ) -> OSStatus;
    pub(super) fn AudioObjectGetPropertyData(
        inObjectID: AudioObjectID,
        inAddress: *const AudioObjectPropertyAddress,
        inQualifierDataSize: u32,
        inQualifierData: *const c_void,
        ioDataSize: *mut u32,
        outData: *mut c_void,
    ) -> OSStatus;
    pub(super) fn AudioObjectAddPropertyListener(
        inObjectID: AudioObjectID,
        inAddress: *const AudioObjectPropertyAddress,
        inListener: AudioObjectPropertyListenerProc,
        inClientData: *mut c_void,
    ) -> OSStatus;
    pub(super) fn AudioObjectRemovePropertyListener(
        inObjectID: AudioObjectID,
        inAddress: *const AudioObjectPropertyAddress,
        inListener: AudioObjectPropertyListenerProc,
        inClientData: *mut c_void,
    ) -> OSStatus;

    pub(super) fn AudioHardwareCreateAggregateDevice(
        inDescription: CFDictionaryRef,
        outDeviceID: *mut AudioObjectID,
    ) -> OSStatus;
    pub(super) fn AudioHardwareDestroyAggregateDevice(inDeviceID: AudioObjectID) -> OSStatus;

    pub(super) fn AudioHardwareCreateProcessTap(
        inDescription: *mut AnyObject,
        outTapID: *mut AudioObjectID,
    ) -> OSStatus;
    pub(super) fn AudioHardwareDestroyProcessTap(inTapID: AudioObjectID) -> OSStatus;

    pub(super) fn AudioDeviceCreateIOProcID(
        inDevice: AudioObjectID,
        inProc: AudioDeviceIOProc,
        inClientData: *mut c_void,
        outIOProcID: *mut AudioDeviceIOProcID,
    ) -> OSStatus;
    pub(super) fn AudioDeviceDestroyIOProcID(
        inDevice: AudioObjectID,
        inIOProcID: AudioDeviceIOProcID,
    ) -> OSStatus;
    pub(super) fn AudioDeviceStart(
        inDevice: AudioObjectID,
        inProcID: AudioDeviceIOProcID,
    ) -> OSStatus;
    pub(super) fn AudioDeviceStop(
        inDevice: AudioObjectID,
        inProcID: AudioDeviceIOProcID,
    ) -> OSStatus;

    pub(super) fn AudioComponentFindNext(
        inComponent: AudioComponent,
        inDesc: *const AudioComponentDescription,
    ) -> AudioComponent;
    pub(super) fn AudioComponentInstanceNew(
        inComponent: AudioComponent,
        outInstance: *mut AudioUnit,
    ) -> OSStatus;
    pub(super) fn AudioComponentInstanceDispose(inInstance: AudioUnit) -> OSStatus;
    pub(super) fn AudioUnitInitialize(inUnit: AudioUnit) -> OSStatus;
    pub(super) fn AudioUnitUninitialize(inUnit: AudioUnit) -> OSStatus;
    pub(super) fn AudioOutputUnitStart(ci: AudioUnit) -> OSStatus;
    pub(super) fn AudioOutputUnitStop(ci: AudioUnit) -> OSStatus;
    pub(super) fn AudioUnitSetProperty(
        inUnit: AudioUnit,
        inID: u32,
        inScope: u32,
        inElement: u32,
        inData: *const c_void,
        inDataSize: u32,
    ) -> OSStatus;
    pub(super) fn AudioUnitGetProperty(
        inUnit: AudioUnit,
        inID: u32,
        inScope: u32,
        inElement: u32,
        outData: *mut c_void,
        ioDataSize: *mut u32,
    ) -> OSStatus;
    pub(super) fn AudioUnitRender(
        inUnit: AudioUnit,
        ioActionFlags: *mut u32,
        inTimeStamp: *const AudioTimeStamp,
        inOutputBusNumber: u32,
        inNumberFrames: u32,
        ioData: *mut AudioBufferList,
    ) -> OSStatus;
}

pub(super) fn osstatus_err(context: &str, status: OSStatus) -> AudioError {
    AudioError::with_code(
        "audio.unavailable",
        format!("{context} (OSStatus {status})"),
    )
}

pub(super) fn property_address(
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

pub(super) fn get_property_value<T: Copy + Default>(
    object_id: AudioObjectID,
    address: &AudioObjectPropertyAddress,
) -> Result<T, OSStatus> {
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object_id,
            address,
            0,
            ptr::null(),
            &mut size,
            (&mut value as *mut T).cast(),
        )
    };
    if status == 0 { Ok(value) } else { Err(status) }
}

pub(super) fn get_property_vec<T: Copy + Default>(
    object_id: AudioObjectID,
    address: &AudioObjectPropertyAddress,
) -> Result<Vec<T>, OSStatus> {
    let mut size = 0u32;
    let status =
        unsafe { AudioObjectGetPropertyDataSize(object_id, address, 0, ptr::null(), &mut size) };
    if status != 0 {
        return Err(status);
    }
    let elem_size = std::mem::size_of::<T>();
    let count = (size as usize) / elem_size;
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut values = vec![T::default(); count];
    let status = unsafe {
        AudioObjectGetPropertyData(
            object_id,
            address,
            0,
            ptr::null(),
            &mut size,
            values.as_mut_ptr().cast(),
        )
    };
    if status == 0 {
        let actual = ((size as usize) / elem_size).min(values.len());
        values.truncate(actual);
        Ok(values)
    } else {
        Err(status)
    }
}

pub(super) fn get_cf_string_property(
    object_id: AudioObjectID,
    address: &AudioObjectPropertyAddress,
) -> Result<String, OSStatus> {
    let mut cf_str: CFStringRef = ptr::null();
    let mut size = std::mem::size_of::<CFStringRef>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            object_id,
            address,
            0,
            ptr::null(),
            &mut size,
            (&mut cf_str as *mut CFStringRef).cast(),
        )
    };
    if status != 0 {
        return Err(status);
    }
    if cf_str.is_null() {
        return Ok(String::new());
    }
    let string = unsafe { CFString::wrap_under_create_rule(cf_str) };
    Ok(string.to_string())
}

pub(super) fn microphone_authorization_denied() -> bool {
    let Some(cls) = AnyClass::get(c"AVCaptureDevice") else {
        return false;
    };
    let media_type = NSString::from_str("soun");
    // AVAuthorizationStatus: 0 NotDetermined, 1 Restricted, 2 Denied, 3 Authorized
    let status: isize = unsafe { msg_send![cls, authorizationStatusForMediaType: &*media_type] };
    matches!(status, 1 | 2)
}

#[derive(Clone, Debug)]
pub(super) enum TapMode<'a> {
    GlobalExcluding {
        excluded_process_objects: &'a [AudioObjectID],
    },
    DeviceExcluding {
        excluded_process_objects: &'a [AudioObjectID],
        device_uid: &'a str,
        stream: isize,
    },
    ProcessesOnly {
        process_objects: &'a [AudioObjectID],
    },
}

pub(super) struct ProcessTapHandle {
    pub tap_id: AudioObjectID,
    pub uid: String,
    pub format: AudioStreamBasicDescription,
}

impl Drop for ProcessTapHandle {
    fn drop(&mut self) {
        if self.tap_id != kAudioObjectUnknown {
            unsafe {
                let _ = AudioHardwareDestroyProcessTap(self.tap_id);
            }
            self.tap_id = kAudioObjectUnknown;
        }
    }
}

fn ns_number_array(ids: &[AudioObjectID]) -> Retained<NSArray<NSNumber>> {
    let items: Vec<Retained<NSNumber>> = ids
        .iter()
        .map(|&id| NSNumber::numberWithUnsignedInt(id))
        .collect();
    NSArray::from_retained_slice(&items)
}

pub(super) fn create_process_tap(mode: TapMode<'_>) -> Result<ProcessTapHandle, AudioError> {
    let Some(cls) = AnyClass::get(c"CATapDescription") else {
        return Err(AudioError::with_code(
            "audio.process_loopback_unavailable",
            "macOS 14.2 or later is required for Core Audio Process Taps",
        ));
    };

    let alloc: Allocated<AnyObject> = unsafe { msg_send![cls, alloc] };

    let desc: Option<Retained<AnyObject>> = match mode {
        TapMode::GlobalExcluding {
            excluded_process_objects,
        } => {
            let array = ns_number_array(excluded_process_objects);
            unsafe { msg_send![alloc, initStereoGlobalTapButExcludeProcesses: &*array] }
        }
        TapMode::DeviceExcluding {
            excluded_process_objects,
            device_uid,
            stream,
        } => {
            let array = ns_number_array(excluded_process_objects);
            let uid = NSString::from_str(device_uid);
            unsafe {
                msg_send![
                    alloc,
                    initExcludingProcesses: &*array,
                    andDeviceUID: &*uid,
                    withStream: stream
                ]
            }
        }
        TapMode::ProcessesOnly { process_objects } => {
            let array = ns_number_array(process_objects);
            unsafe { msg_send![alloc, initStereoMixdownOfProcesses: &*array] }
        }
    };

    let Some(desc) = desc else {
        return Err(AudioError::new("Failed to initialize CATapDescription"));
    };

    let tap_name = NSString::from_str("VRCS Audio Tap");
    unsafe {
        let _: () = msg_send![&*desc, setName: &*tap_name];
        let _: () = msg_send![&*desc, setPrivate: true];
        let _: () = msg_send![&*desc, setMuteBehavior: 0_isize];
    }

    let mut tap_id: AudioObjectID = kAudioObjectUnknown;
    let desc_ptr: *mut AnyObject = Retained::as_ptr(&desc).cast_mut();
    let status = unsafe { AudioHardwareCreateProcessTap(desc_ptr, &mut tap_id) };
    if status != 0 || tap_id == kAudioObjectUnknown {
        if status == kAudioHardwareUnimplementedError {
            return Err(AudioError::with_code(
                "audio.process_loopback_unavailable",
                "Core Audio Process Taps are unavailable on this macOS version",
            ));
        }
        if status == kAudioHardwareIllegalOperationError || status == -54 {
            return Err(AudioError::with_code(
                "audio.permission_denied",
                format!("System audio capture permission was denied (OSStatus {status})"),
            ));
        }
        return Err(AudioError::retryable_with_code(
            "audio.unavailable",
            format!("AudioHardwareCreateProcessTap failed (OSStatus {status})"),
        ));
    }

    let mut guard = ProcessTapHandle {
        tap_id,
        uid: String::new(),
        format: AudioStreamBasicDescription::default(),
    };
    guard.uid = get_cf_string_property(
        tap_id,
        &property_address(kAudioTapPropertyUID, kAudioObjectPropertyScopeGlobal),
    )
    .map_err(|err| osstatus_err("Failed to query Core Audio tap UID", err))?;

    guard.format = get_property_value(
        tap_id,
        &property_address(kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal),
    )
    .map_err(|err| osstatus_err("Failed to query Core Audio tap format", err))?;

    Ok(guard)
}

pub(super) struct AggregateDeviceHandle {
    pub device_id: AudioObjectID,
}

impl Drop for AggregateDeviceHandle {
    fn drop(&mut self) {
        if self.device_id != kAudioObjectUnknown {
            unsafe {
                let _ = AudioHardwareDestroyAggregateDevice(self.device_id);
            }
            self.device_id = kAudioObjectUnknown;
        }
    }
}

pub(super) fn create_tap_aggregate_device(
    name: &str,
    aggregate_uid: &str,
    tap_uid: &str,
) -> Result<AggregateDeviceHandle, AudioError> {
    let mut tap_entry = CFMutableDictionary::<*const c_void, *const c_void>::new();
    let sub_uid_key = CFString::new("uid");
    let sub_uid_val = CFString::new(tap_uid);
    let drift_key = CFString::new("drift");
    let drift_val = CFNumber::from(1i32);
    tap_entry.set(sub_uid_key.as_CFTypeRef(), sub_uid_val.as_CFTypeRef());
    tap_entry.set(drift_key.as_CFTypeRef(), drift_val.as_CFTypeRef());

    let tap_entry_cf: CFType = unsafe { CFType::wrap_under_get_rule(tap_entry.as_CFTypeRef()) };
    let taps_array = CFArray::from_CFTypes(&[tap_entry_cf]);

    let mut desc = CFMutableDictionary::<*const c_void, *const c_void>::new();
    let name_key = CFString::new("name");
    let name_val = CFString::new(name);
    let uid_key = CFString::new("uid");
    let uid_val = CFString::new(aggregate_uid);
    let private_key = CFString::new("private");
    let private_val = CFNumber::from(1i32);
    let stacked_key = CFString::new("stacked");
    let stacked_val = CFNumber::from(0i32);
    let autostart_key = CFString::new("tapautostart");
    let autostart_val = CFNumber::from(1i32);
    let taps_key = CFString::new("taps");

    desc.set(name_key.as_CFTypeRef(), name_val.as_CFTypeRef());
    desc.set(uid_key.as_CFTypeRef(), uid_val.as_CFTypeRef());
    desc.set(private_key.as_CFTypeRef(), private_val.as_CFTypeRef());
    desc.set(stacked_key.as_CFTypeRef(), stacked_val.as_CFTypeRef());
    desc.set(autostart_key.as_CFTypeRef(), autostart_val.as_CFTypeRef());
    desc.set(taps_key.as_CFTypeRef(), taps_array.as_CFTypeRef());

    let mut device_id: AudioObjectID = kAudioObjectUnknown;
    let status =
        unsafe { AudioHardwareCreateAggregateDevice(desc.as_concrete_TypeRef(), &mut device_id) };
    if status != 0 || device_id == kAudioObjectUnknown {
        return Err(AudioError::retryable_with_code(
            "audio.unavailable",
            format!("AudioHardwareCreateAggregateDevice failed (OSStatus {status})"),
        ));
    }
    Ok(AggregateDeviceHandle { device_id })
}
