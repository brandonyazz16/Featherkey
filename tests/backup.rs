#[test]
fn reads_the_sites_backup() {
    let Ok(p) = std::env::var("FK_BACKUP") else { return };
    let d = std::env::temp_dir().join("fk-test");
    let _ = std::fs::remove_dir_all(&d);
    std::env::set_var("FEATHERKEY_HOME", &d);
    let mut s = featherkey::store::Store::open();
    let m = s.load_backup(p.as_ref(), &mut |_| {}).unwrap();
    println!("{m}");
    assert_eq!(s.songs.len(), 40);
    println!("{:?}", s.all_folders());
    println!("again: {}", s.load_backup(p.as_ref(), &mut |_| {}).unwrap());
    let s = featherkey::store::Store::open();
    assert_eq!(s.songs.len(), 40);
    assert_eq!(s.settings.speed, 31.);
    assert!(s.settings.mods.mirror);
    let mut bad = 0;
    for x in &s.songs {
        let a = featherkey::audio::decode(s.audio(x).unwrap()).map(|a| a.seconds());
        if a.as_ref()
            .map_or(true, |a| *a + 0.5 < x.charts[0].notes.last().unwrap().time)
        {
            bad += 1;
            println!("{} {:?}", x.title, a)
        }
    }
    assert_eq!(bad, 0);
    println!("preview {:?}", s.songs[1].preview);
}
