//! Shared recovery arithmetic, independent of when an OOM is observed.

/// Keep the existing recovery floor without raising an explicitly lower budget.
/// Use this for both the frame loop and loading-time recovery.
pub(crate) fn texture_budget_after_oom(budget: u64) -> u64 {
    if budget == 0 {
        return 600_000_000;
    }
    let reduced = budget / 5 * 3 + budget % 5 * 3 / 5;
    reduced.max(300_000_000).min(budget)
}

#[cfg(test)]
mod tests {
    use super::texture_budget_after_oom;

    #[test]
    fn recovery_never_raises_a_known_budget_or_overflows() {
        assert_eq!(texture_budget_after_oom(0), 600_000_000);
        assert_eq!(texture_budget_after_oom(1_482_000_000), 889_200_000);
        assert_eq!(texture_budget_after_oom(400_000_000), 300_000_000);
        assert_eq!(texture_budget_after_oom(250_000_000), 250_000_000);
        assert_eq!(texture_budget_after_oom(u64::MAX), u64::MAX / 5 * 3);
    }
}
