/// The game's name hash: crc32 of the lower-case path, with its length above it.
pub fn hash40(s: &str) -> u64 {
    let low = s.to_ascii_lowercase();
    crc32fast::hash(low.as_bytes()) as u64 | ((low.len() as u64 & 0xFF) << 32)
}

/// The hash of a path from the hashes of its folder (with the last "/") and its name.
pub fn join(folder: u64, name: u64) -> u64 {
    let n = (name >> 32) as usize;
    let zeros = vec![0u8; n];
    let run = |init: u32| {
        let mut h = crc32fast::Hasher::new_with_initial(init);
        h.update(&zeros);
        h.finalize()
    };
    let shifted = run(folder as u32) ^ run(0);
    ((name as u32 ^ shifted) as u64) | (((folder >> 32) + (name >> 32)) << 32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hashes() {
        assert_eq!(hash40("dummy"), 0x54ff4f23f);
        assert_eq!(join(hash40("fighter/luigi/model/body/c00/"), hash40("model.numshb")), hash40("fighter/luigi/model/body/c00/model.numshb"));
    }
}
