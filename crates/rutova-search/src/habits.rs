//! How often apps are used.

pub use rutova_win::habits::read;

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows the order on this PC.
    #[test]
    #[ignore = "prints what is used on this PC"]
    fn live_habits() {
        let apps = crate::apps::list().unwrap();
        let found = read(apps.iter().map(|app| (&*app.item.id, &*app.target)));
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let items: Vec<_> = apps.iter().map(|app| app.item.clone()).collect();
        let book = rutova_core::search::SearchBook { habits: found, ..Default::default() };
        let title = |index: &usize| items[*index].title.clone();
        println!("first screen: {:?}", rutova_core::search::home(&items, &book, now).suggestions.iter().map(title).collect::<Vec<_>>());
        for letter in 'a'..='z' {
            let best = rutova_core::search::search(&items, &letter.to_string(), &book, now, 3);
            println!("{letter}: {:?}", best.iter().map(title).collect::<Vec<_>>());
        }
    }
}
