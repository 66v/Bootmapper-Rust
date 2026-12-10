//! Feature 리포트를 주고받는 통로의 약속.
//!
//! 실제 구현은 `bm-hid` 에 있다. 여기에 약속만 두는 이유는, 키보드에 보내는 요청의
//! 길이와 순서를 가짜 통로로 시험하기 위해서다.

/// Feature 리포트를 주고받는 통로.
pub trait FeatureTransport {
    type Error: std::error::Error + 'static;

    /// Feature 리포트를 읽는다.
    ///
    /// `length` 는 USB 요청의 wLength 로 그대로 나간다. 펌웨어가 이 값을 명령 번호로 쓰므로
    /// 아무 값이나 넣으면 안 된다. 돌려주는 벡터의 길이도 `length` 이고, 펌웨어가 보낸
    /// 데이터가 첫 바이트부터 들어 있다. 실제로 받은 길이는 OS 가 알려 주지 않는다.
    fn get_feature(&self, report_id: u8, length: usize) -> Result<Vec<u8>, Self::Error>;

    /// Feature 리포트를 쓴다.
    ///
    /// `data[0]` 은 리포트 ID 여야 한다. `data` 를 **받은 길이 그대로** 보낸다.
    ///
    /// 구현은 뒤를 채우면 안 된다. 펌웨어는 0 으로 채운 자리를 부트로더 진입 명령으로 읽고,
    /// 부트로더는 둘째 바이트가 `0xFE` 인 명령을 EEPROM 지우기로 읽는다.
    fn set_feature(&self, data: &[u8]) -> Result<(), Self::Error>;
}
