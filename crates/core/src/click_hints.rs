//! Equal-width home-row codes: no complete hint can be another's prefix.
pub fn labels(count: usize) -> Vec<String> {
    const KEYS: &[u8] = b"ASDFGHJKL";
    let width = count.saturating_sub(1).max(1).ilog(KEYS.len()) + 1;
    (0..count)
        .map(|mut index| {
            let mut label = String::new();
            for _ in 0..width {
                label.insert(0, KEYS[index % KEYS.len()] as char);
                index /= KEYS.len();
            }
            label
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_hints_are_prefix_free_and_filter_until_a_complete_match() {
        assert!(labels(0).is_empty());
        assert_eq!(labels(9), ["A", "S", "D", "F", "G", "H", "J", "K", "L"]);
        let hints = labels(10);
        assert_eq!(hints[0], "AA");
        assert_eq!(hints[9], "SA");
        assert_eq!(hints.iter().filter(|s| s.starts_with('S')).count(), 1);
        assert_eq!(labels(82)[81], "SAA");
    }
}
