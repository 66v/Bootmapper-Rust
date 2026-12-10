//! 키보드에 있는 내용과 화면에서 고친 내용 한 쌍.
//!
//! 탭마다 같은 규칙을 쓴다. 화면에서 고친 내용은 올리기 전까지 키보드에 쓰지 않고,
//! 키보드에서 새로 읽어도 고치던 내용은 지우지 않는다.

#[derive(Default)]
pub struct Edited {
    /// 키보드에 있는 내용.
    pub device: Vec<u8>,
    /// 화면에서 고친 내용. `device` 와 길이가 같다.
    pub edited: Vec<u8>,
}

impl Edited {
    /// 키보드에서 새로 읽은 내용을 받는다. 화면에서 고치던 것이 있으면 그대로 둔다.
    ///
    /// 길이가 달라졌으면 다른 종류의 키보드이므로 고치던 것을 버린다.
    pub fn set_device(&mut self, data: Vec<u8>) {
        if !self.has_edits() || self.edited.len() != data.len() {
            self.edited = data.clone();
        }
        self.device = data;
    }

    /// 키보드에 올리지 않은 고친 내용이 있는가.
    pub fn has_edits(&self) -> bool {
        self.edited != self.device
    }

    /// 고친 내용을 버리고 키보드의 내용으로 되돌린다.
    pub fn discard(&mut self) {
        self.edited = self.device.clone();
    }

    /// `size` 바이트씩 나눴을 때 키보드와 다른 조각의 번호(0부터).
    pub fn changed_chunks(&self, size: usize) -> Vec<usize> {
        self.device
            .chunks(size)
            .zip(self.edited.chunks(size))
            .enumerate()
            .filter(|(_, (old, new))| old != new)
            .map(|(index, _)| index)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_read_replaces_the_screen_when_nothing_was_edited() {
        let mut buffer = Edited::default();
        buffer.set_device(vec![1; 8]);

        buffer.set_device(vec![2; 8]);

        assert_eq!(buffer.edited, vec![2; 8]);
        assert!(!buffer.has_edits());
    }

    #[test]
    fn fresh_read_keeps_what_the_user_was_editing() {
        let mut buffer = Edited::default();
        buffer.set_device(vec![1; 8]);
        buffer.edited[3] = 9;

        buffer.set_device(vec![1; 8]);

        assert_eq!(buffer.edited[3], 9);
        assert_eq!(buffer.changed_chunks(4), [0]);
    }

    #[test]
    fn another_size_discards_the_edits() {
        let mut buffer = Edited::default();
        buffer.set_device(vec![1; 8]);
        buffer.edited[3] = 9;

        buffer.set_device(vec![3; 12]);

        assert_eq!(buffer.edited, vec![3; 12]);
    }

    #[test]
    fn discard_goes_back_to_the_keyboard() {
        let mut buffer = Edited::default();
        buffer.set_device(vec![1; 8]);
        buffer.edited[0] = 5;

        buffer.discard();

        assert!(!buffer.has_edits());
    }
}
