//! Reproducible malformed-input test cases. Never used to generate application secrets.
pub(crate) struct CaseRng(u64);

impl CaseRng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        let mut state = self.0;
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.0 = state;
        (state >> 16) as u32
    }

    pub(crate) fn index(&mut self, limit: usize) -> usize {
        assert!(limit > 0);
        self.next_u32() as usize % limit
    }

    pub(crate) fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next_u32() as u8).collect()
    }
}
