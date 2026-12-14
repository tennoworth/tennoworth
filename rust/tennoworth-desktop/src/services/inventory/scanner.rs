use game_acquisition::inventory::InventoryScanner;
use std::sync::OnceLock;

pub(crate) fn scanner() -> &'static InventoryScanner {
    static SCANNER: OnceLock<InventoryScanner> = OnceLock::new();
    SCANNER.get_or_init(InventoryScanner::new)
}
