//! Windows 구현. SetupAPI 로 HID 장치를 찾고 `HidD_GetFeature` / `HidD_SetFeature` 로 통신한다.
//!
//! 예전 도구 `gbmgr.exe` 가 쓰던 것과 같은 API 다.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid,
    HidD_GetPreparsedData, HidD_GetProductString, HidD_GetSerialNumberString, HidD_SetFeature,
    HidP_GetCaps, HIDD_ATTRIBUTES,
    HIDP_CAPS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

use crate::{DeviceEntry, HidError};

/// `HidP_GetCaps` 가 성공했을 때 돌려주는 값.
const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;

fn os_error(call: &'static str) -> HidError {
    // SAFETY: 인자가 없고 스레드별 오류 값을 읽기만 한다.
    HidError::Os { call, code: unsafe { GetLastError() } }
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 닫는 것을 잊지 않도록 감싼 장치 핸들.
pub(crate) struct Handle(HANDLE);

impl Handle {
    fn open_with_access(path: &str, access: u32) -> Result<Self, HidError> {
        let wide = to_wide(path);
        // SAFETY: wide 는 0 으로 끝나는 UTF-16 문자열이고 호출이 끝날 때까지 살아 있다.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(os_error("CreateFileW"));
        }
        Ok(Handle(handle))
    }

    /// 읽기·쓰기용으로 연다.
    pub(crate) fn open(path: &str) -> Result<Self, HidError> {
        Self::open_with_access(path, GENERIC_READ | GENERIC_WRITE)
    }

    /// 속성만 물어볼 용도로 연다. 키보드 컬렉션처럼 OS 가 잡고 있는 장치도 열린다.
    fn open_for_query(path: &str) -> Result<Self, HidError> {
        Self::open_with_access(path, 0)
    }

    pub(crate) fn get_feature(&self, report_id: u8, length: usize) -> Result<Vec<u8>, HidError> {
        let mut buffer = vec![0u8; length];
        buffer[0] = report_id;
        // SAFETY: buffer 는 length 바이트이고 호출이 끝날 때까지 살아 있다.
        let ok = unsafe {
            HidD_GetFeature(self.0, buffer.as_mut_ptr() as *mut c_void, length as u32)
        };
        if ok == 0 {
            return Err(os_error("HidD_GetFeature"));
        }
        Ok(buffer)
    }

    pub(crate) fn set_feature(&self, data: &[u8]) -> Result<(), HidError> {
        // SAFETY: data 는 data.len() 바이트이고 호출이 끝날 때까지 살아 있다.
        let ok = unsafe {
            HidD_SetFeature(self.0, data.as_ptr() as *const c_void, data.len() as u32)
        };
        if ok == 0 {
            return Err(os_error("HidD_SetFeature"));
        }
        Ok(())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: self.0 은 CreateFileW 가 준 유효한 핸들이고 여기서 한 번만 닫는다.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// `HidD_GetProductString` 처럼 문자열을 버퍼에 채워 주는 함수의 모양.
type StringQuery = unsafe extern "system" fn(HANDLE, *mut c_void, u32) -> u8;

/// 장치가 알려 주는 문자열(제품 이름, 시리얼 번호). 없거나 읽지 못하면 빈 문자열을 돌려준다.
fn device_string(handle: &Handle, query: StringQuery) -> String {
    let mut buffer = [0u16; 127];
    // SAFETY: buffer 는 호출이 끝날 때까지 살아 있고, 넘기는 크기는 buffer 의 바이트 수다.
    let ok = unsafe {
        query(handle.0, buffer.as_mut_ptr() as *mut c_void, (buffer.len() * size_of::<u16>()) as u32)
    };
    if ok == 0 {
        return String::new();
    }
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// 장치 경로 하나에서 ID 와 usage 를 읽는다. 열 수 없는 장치는 `None`.
fn describe(path: &str) -> Option<DeviceEntry> {
    let handle = Handle::open_for_query(path).ok()?;

    // SAFETY: 0 으로 채운 구조체에 크기를 적어 넘긴다. 구조체는 호출이 끝날 때까지 살아 있다.
    let mut attributes: HIDD_ATTRIBUTES = unsafe { zeroed() };
    attributes.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
    if unsafe { HidD_GetAttributes(handle.0, &mut attributes) } == 0 {
        return None;
    }

    // SAFETY: preparsed 는 HidD_GetPreparsedData 가 채우고, 아래에서 반드시 해제한다.
    let mut preparsed = unsafe { zeroed() };
    if unsafe { HidD_GetPreparsedData(handle.0, &mut preparsed) } == 0 {
        return None;
    }
    let mut caps: HIDP_CAPS = unsafe { zeroed() };
    let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
    unsafe {
        HidD_FreePreparsedData(preparsed);
    }
    if status != HIDP_STATUS_SUCCESS {
        return None;
    }

    Some(DeviceEntry {
        path: path.to_string(),
        vendor_id: attributes.VendorID,
        product_id: attributes.ProductID,
        release: attributes.VersionNumber,
        usage_page: caps.UsagePage,
        usage: caps.Usage,
        feature_report_len: caps.FeatureReportByteLength,
        product: device_string(&handle, HidD_GetProductString),
        serial: device_string(&handle, HidD_GetSerialNumberString),
    })
}

/// 지금 연결된 HID 장치의 경로를 모두 모은다.
fn device_paths() -> Result<Vec<String>, HidError> {
    let mut hid_guid: GUID = unsafe { zeroed() };
    // SAFETY: hid_guid 는 유효한 쓰기 대상이다.
    unsafe {
        HidD_GetHidGuid(&mut hid_guid);
    }

    // SAFETY: hid_guid 는 호출 동안 살아 있고 나머지 인자는 "없음"이다.
    let device_set = unsafe {
        SetupDiGetClassDevsW(&hid_guid, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
    };
    if device_set as isize == -1 {
        return Err(os_error("SetupDiGetClassDevsW"));
    }

    let mut paths = Vec::new();
    let mut index = 0u32;
    loop {
        let mut interface: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        interface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        // SAFETY: device_set 은 위에서 얻은 유효한 목록이고 interface 는 크기를 적은 구조체다.
        let more = unsafe {
            SetupDiEnumDeviceInterfaces(device_set, null(), &hid_guid, index, &mut interface)
        };
        if more == 0 {
            break; // 목록의 끝
        }
        index += 1;

        // 먼저 필요한 크기를 묻는다. 이 호출은 실패로 돌아오는 것이 정상이다.
        let mut required = 0u32;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                device_set,
                &interface,
                null_mut(),
                0,
                &mut required,
                null_mut(),
            );
        }
        if (required as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
            continue;
        }

        // 구조체 뒤에 경로 문자열이 이어지는 가변 길이 데이터다. u16 정렬에 맞춰 버퍼를 잡는다.
        let mut buffer = vec![0u16; (required as usize + 1) / 2];
        let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        // SAFETY: buffer 는 required 바이트 이상이고, cbSize 에는 고정 부분의 크기를 적는다.
        let ok = unsafe {
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            SetupDiGetDeviceInterfaceDetailW(
                device_set,
                &interface,
                detail,
                required,
                null_mut(),
                null_mut(),
            )
        };
        if ok == 0 {
            continue;
        }

        // 경로는 cbSize(4바이트) 바로 뒤, 곧 u16 두 칸 뒤에서 시작해 0 으로 끝난다.
        let path_units = &buffer[2..];
        let end = path_units.iter().position(|&unit| unit == 0).unwrap_or(path_units.len());
        paths.push(String::from_utf16_lossy(&path_units[..end]));
    }

    // SAFETY: device_set 은 위에서 얻은 목록이고 여기서 한 번만 해제한다.
    unsafe {
        SetupDiDestroyDeviceInfoList(device_set);
    }
    Ok(paths)
}

pub(crate) fn list_devices(vendor_id: u16, product_id: u16) -> Result<Vec<DeviceEntry>, HidError> {
    Ok(device_paths()?
        .iter()
        .filter_map(|path| describe(path))
        .filter(|entry| entry.vendor_id == vendor_id && entry.product_id == product_id)
        .collect())
}
