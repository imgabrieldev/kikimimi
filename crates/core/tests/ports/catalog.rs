use recorder_core::adapters::driven::catalog::memory::MemoryCatalog;
use recorder_core::adapters::driven::catalog::sqlite::SqliteCatalog;
use recorder_core::ports::driven::catalog::Catalog;

use super::{recording, said};

fn contract(catalog: &dyn Catalog) {
    let (old, new) = (recording("aaa-aaaa-aaa", 0), recording("bbb-bbbb-bbb", 5));
    catalog.index(&new, &said(&[(0, "Bia", "O orçamento de março"), (5000, "Ana", "100% certo")])).unwrap();
    catalog.index(&old, &said(&[(0, "Ana", "Orcamento"), (900, "Bia", "Até logo")])).unwrap();

    let list = catalog.list().unwrap();
    assert_eq!(list.iter().map(|s| &s.id).collect::<Vec<_>>(), [&new.id, &old.id], "newest first");
    assert_eq!(list[0].people, ["Bia", "Ana"]);
    assert_eq!(list[0].first_words, "O orçamento de março");

    let found = |text: &str| -> Vec<(String, i64)> {
        catalog.search(text).unwrap().into_iter().map(|h| (h.id.as_str().into(), h.line.start)).collect()
    };
    let (o, n) = (old.id.as_str().to_string(), new.id.as_str().to_string());
    assert_eq!(found("ORÇAMENTO"), [(n.clone(), 0), (o.clone(), 0)]);
    assert_eq!(found("bia"), [(n.clone(), 0), (o.clone(), 900)], "a speaker is found too");
    assert_eq!(found("0%"), [(n.clone(), 5000)], "a percent sign is only itself");
    assert_eq!(found("a_a"), []);
    assert_eq!(found("  "), []);

    catalog.index(&new, &said(&[(0, "Bia", "Outra coisa")])).unwrap();
    assert_eq!(found("orcamento"), [(o, 0)], "what was indexed before is replaced");
    assert_eq!(catalog.list().unwrap().len(), 2);

    catalog.remove(&old.id).unwrap();
    assert_eq!(found("orcamento"), []);
    assert_eq!(catalog.list().unwrap().len(), 1);
    catalog.clear().unwrap();
    assert_eq!(catalog.list().unwrap(), []);
    assert_eq!(found("outra"), []);
}

#[test]
fn memory() {
    contract(&MemoryCatalog::default());
}

#[test]
fn sqlite() {
    let dir = tempfile::tempdir().unwrap();
    contract(&SqliteCatalog::open(&dir.path().join("catalog.db")).unwrap());
}
