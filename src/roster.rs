//! Tobal 2 SLPM-86033, in fresh-save versus selection order. The disc
//! model index, the displayed order and the move bank order all differ.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Starter {
    pub name: &'static str,
    pub models: [usize; 2],
    pub bank: u16,
    /// Top left in the 8-bit page at (832, 0). Portraits are 56 by 70.
    pub portrait: [u8; 2],
    pub palette_row: u16,
}
const fn actor(
    name: &'static str,
    model: usize,
    bank: u16,
    portrait: [u8; 2],
    palette_row: u16,
) -> Starter {
    Starter {
        name,
        models: [model, model + 3],
        bank,
        portrait,
        palette_row,
    }
}
pub const STARTERS: [Starter; 10] = [
    actor("CHUJI", 13, 616, [112, 70], 501),
    actor("EPON", 19, 618, [112, 0], 510),
    actor("OLIEMS", 25, 617, [0, 70], 506),
    actor("HOM", 31, 619, [0, 140], 504),
    actor("FEI", 37, 620, [168, 70], 503),
    actor("MARY", 43, 621, [56, 70], 505),
    actor("ILL", 49, 622, [56, 0], 507),
    actor("GREN", 85, 627, [56, 140], 502),
    actor("DOCTOR V", 73, 623, [168, 0], 500),
    actor("CHACO", 79, 624, [0, 0], 508),
];
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_and_bank_ids_are_unique() {
        use std::collections::BTreeSet;
        let mut models = BTreeSet::new();
        let mut banks = BTreeSet::new();
        for starter in STARTERS {
            assert!(banks.insert(starter.bank));
            assert!(starter.models.into_iter().all(|id| models.insert(id)));
            assert!(starter.portrait[0] <= 200 && starter.portrait[1] <= 186);
        }
    }
}
