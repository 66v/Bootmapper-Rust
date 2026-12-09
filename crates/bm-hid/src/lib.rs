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
    /// 디스크립터에 적힌 Feature 리포트의 최대 길이. Windows 가 쓰기 버퍼에 요구하는 길이다.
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
            self.inner.set_feature(&windows_buffer(data, self.feature_report_len)?)
        }
        #[cfg(not(windows))]
        {
            Err(HidError::Unsupported)
        }
    }
}

/// Windows 의 `HidD_SetFeature` 에 넘길 버퍼를 만든다.
///
/// Windows 는 이 컬렉션에서 가장 긴 Feature 리포트의 길이(이 키보드는 132)보다 짧은 버퍼를
/// 받지 않는다. 그래서 8바이트짜리 옵션 쓰기도 132바이트 버퍼로 넘겨야 한다. 늘어난 자리를
/// Windows 가 키보드로 실제로 내보내는지는 확인하지 못했다. 내보내더라도 문제가 없도록
/// 펌웨어가 모르는 옵션 번호(`WRITE_PADDING`)로 채운다. 0 으로 채우면 부트로더 진입 명령이 된다.
///
/// 더 긴 데이터는 Windows 가 말없이 잘라 보내므로 받지 않는다.
#[cfg(any(windows, test))]
fn windows_buffer(data: &[u8], feature_report_len: usize) -> Result<Vec<u8>, HidError> {
    if data.len() > feature_report_len {
        return Err(HidError::InvalidArgument("보낼 데이터가 Feature 리포트보다 깁니다"));
    }
    let mut buffer = data.to_vec();
    buffer.resize(feature_report_len, bm_core::protocol::WRITE_PADDING);
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_write_is_padded_with_a_value_the_firmware_ignores() {
        let buffer = windows_buffer(&[1, 0x89, 7, 0, 0, 0, 0, 0], 132).unwrap();

        assert_eq!(buffer.len(), 132);
        assert_eq!(buffer[..8], [1, 0x89, 7, 0, 0, 0, 0, 0]);
        assert!(buffer[8..].iter().all(|&byte| byte == 0xFF));
        // 8바이트씩 나눴을 때 둘째 바이트가 0 인 패킷이 뒤에 없어야 한다.
        assert!(buffer.chunks(8).skip(1).all(|packet| packet[1] != 0));
    }

    #[test]
    fn full_length_write_goes_out_unchanged() {
        let data: Vec<u8> = (0..132).map(|value| value as u8).collect();

        assert_eq!(windows_buffer(&data, 132).unwrap(), data);
    }

    #[test]
    fn longer_write_is_refused() {
        assert!(matches!(
            windows_buffer(&[2; 133], 132),
            Err(HidError::InvalidArgument(_))
        ));
    }
}
