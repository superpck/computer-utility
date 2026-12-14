use super::{ScanContext, home, walk_files};
use crate::models::JunkItem;
use rayon::prelude::*;

fn is_large(size: u64) -> bool {
    size > 250_000_000
}

pub fn scan(ctx: &ScanContext<'_>) -> Result<(Vec<JunkItem>, Vec<String>), String> {
    let (files, errors) = walk_files(&home()?, ctx);
    let mut large: Vec<_> = files.into_par_iter().filter(|f| is_large(f.size)).collect();
    large.sort_by(|a, b| b.size.cmp(&a.size));
    Ok((large, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_strictly_greater_than_250_decimal_megabytes() {
        assert!(!is_large(250_000_000));
        assert!(is_large(250_000_001));
    }
}
