//! 키보드와 HID Feature 리포트를 주고받는 계층.
//!
//! 예전 클라이언트는 이 일을 `gbmgr` 라는 별도 실행 파일에 맡겼다. 여기서는 OS 의 HID API 를
//! 직접 부른다. `hidapi` 같은 범용 라이브러리를 쓰지 않는 이유는 **보내는 길이를 정확히
//! 지켜야 하기 때문**이다. 이 펌웨어는 읽기 요청의 길이를 명령 번호로 쓰고, 쓰기 데이터 뒤에
//! 0 이 채워져 오면 다른 명령으로 해석한다. (`bm-core` 의 `protocol` 모듈 설명 참고)

use std::fmt;

#[cfg(windows)]
mod windows;

/// 찾은 HID 장치 하나. Windows 는 최상위 컬렉션마다 장치를 따로 만든다.
#[derive(Debug, Clone)]
pub struct DeviceEntry {
    /// OS 가 장치를 여는 데 쓰는 경로.
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    /// 펌웨어 장치 버전(bcdDevice).
    pub release: u16,
    pub usage_page: u16,
    pub usage: u16,
    /// 디스크립터에 적힌 Feature 리포트의 최대 길이. 리포트 ID 1바이트를 포함한다.
    pub feature_report_len: u16,
    /// 장치가 알려 주는 제품 이름. 읽지 못하면 빈 문자열이다.
    pub product: String,
    /// USB 시리얼 번호. 펌웨어 2.0.0 부터 키보드마다 다른 16자리 16진수(키보드 고유 ID)이고,
    /// 그 전 펌웨어와 부트로더는 보내지 않아 빈 문자열이다.
    pub serial: String,
}

/// 통신 중에 생긴 오류.
#[derive(Debug)]
pub enum HidError {
    /// 조건에 맞는 장치가 연결돼 있지 않다.
    NotFound,
    /// OS 호출이 실패했다. `code` 는 OS 오류 번호다.
    Os { call: &'static str, code: u32 },
    /// 이 OS 에서는 아직 지원하지 않는다.
    Unsupported,
    /// 호출하는 쪽이 넘긴 값이 잘못됐다.
    InvalidArgument(&'static str),
}

impl fmt::Display for HidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HidError::NotFound => write!(f, "키보드를 찾지 못했습니다"),
            HidError::Os { call, code } => write!(f, "{call} 호출이 실패했습니다 (OS 오류 {code})"),
            HidError::Unsupported => write!(f, "이 OS 는 아직 지원하지 않습니다"),
            HidError::InvalidArgument(what) => write!(f, "잘못된 인자입니다: {what}"),
        }
    }
}

impl std::error::Error for HidError {}

pub use bm_core::FeatureTransport;

/// 열려 있는 HID 장치.
pub struct HidDevice {
    #[cfg(windows)]
    inner: windows::Handle,
    /// 디스크립터에 적힌 Feature 리포트의 최대 길이. 이보다 긴 쓰기는 받지 않는다.
    #[cfg(windows)]
    feature_report_len: usize,
}

/// 연결된 HID 장치 가운데 벤더 ID 와 제품 ID 가 맞는 것을 모두 찾는다.
pub fn list_devices(vendor_id: u16, product_id: u16) -> Result<Vec<DeviceEntry>, HidError> {
    #[cfg(windows)]
    {
        windows::list_devices(vendor_id, product_id)
    }
    #[cfg(not(windows))]
    {
        let _ = (vendor_id, product_id);
        Err(HidError::Unsupported)
    }
}

/// 장치를 읽기·쓰기용으로 연다.
pub fn open(entry: &DeviceEntry) -> Result<HidDevice, HidError> {
    #[cfg(windows)]
    {
        Ok(HidDevice {
            inner: windows::Handle::open(&entry.path)?,
            feature_report_len: usize::from(entry.feature_report_len),
        })
    }
    #[cfg(not(windows))]
    {
        let _ = entry;
        Err(HidError::Unsupported)
    }
}

/// 설정용 컬렉션(usage page 가 `usage_page` 인 것)을 찾아 연다.
pub fn open_by_usage_page(
    vendor_id: u16,
    product_id: u16,
    usage_page: u16,
) -> Result<(DeviceEntry, HidDevice), HidError> {
    let entry = list_devices(vendor_id, product_id)?
        .into_iter()
        .find(|entry| entry.usage_page == usage_page)
        .ok_or(HidError::NotFound)?;
    let device = open(&entry)?;
    Ok((entry, device))
}

impl FeatureTransport for HidDevice {
    type Error = HidError;

    fn get_feature(&self, report_id: u8, length: usize) -> Result<Vec<u8>, HidError> {
        if length == 0 {
            return Err(HidError::InvalidArgument("읽을 길이가 0 입니다"));
        }
        #[cfg(windows)]
        {
            self.inner.get_feature(report_id, length)
        }
        #[cfg(not(windows))]
        {
            let _ = report_id;
            Err(HidError::Unsupported)
        }
    }

    fn set_feature(&self, data: &[u8]) -> Result<(), HidError> {
        if data.is_empty() {
            return Err(HidError::InvalidArgument("보낼 데이터가 비어 있습니다"));
        }
        #[cfg(windows)]
        {
            check_write_length(data, self.feature_report_len)?;
            self.inner.set_feature(data)
        }
        #[cfg(not(windows))]
        {
            Err(HidError::Unsupported)
        }
    }
}

/// 쓰기 데이터의 길이를 본다.
///
/// 데이터는 **받은 길이 그대로** OS 에 넘긴다. 뒤를 채우지 않는다. 예전 도구 `gbmgr` 도
/// 옵션 쓰기는 8바이트, 부트로더 명령은 7바이트를 그대로 넘겼다.
///
/// 채우면 안 되는 이유가 둘 있다. 0 으로 채운 자리가 키보드까지 가면 펌웨어가 부트로더 진입
/// 명령으로 읽는다. 부트로더는 둘째 바이트가 `0xFF` 나 `0xFE` 인 명령을 "LED 개수 지우기",
/// "EEPROM 지우기"로 읽으므로 `0xFF` 로 채우는 것도 안전하지 않다.
///
/// 가장 긴 Feature 리포트보다 긴 데이터는 Windows 가 말없이 잘라 보내므로 받지 않는다.
#[cfg(any(windows, test))]
fn check_write_length(data: &[u8], feature_report_len: usize) -> Result<(), HidError> {
    if data.len() > feature_report_len {
        return Err(HidError::InvalidArgument("보낼 데이터가 Feature 리포트보다 깁니다"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_up_to_the_report_length_are_accepted() {
        assert!(check_write_length(&[1, 0x89, 7, 0, 0, 0, 0, 0], 132).is_ok());
        assert!(check_write_length(&[2; 132], 132).is_ok());
    }

    #[test]
    fn longer_write_is_refused() {
        assert!(matches!(
            check_write_length(&[2; 133], 132),
            Err(HidError::InvalidArgument(_))
        ));
    }
}
