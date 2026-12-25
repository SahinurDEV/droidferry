//! Runs the real transfer code over the real MTP protocol, against a virtual
//! phone that is backed by a temporary folder.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use droidferry_lib::demo;
use droidferry_lib::transfer::{download, upload, Failure, Job, SameName, Wanted, NOT_PAUSED};
use mtp_rs::{CancelToken, MtpDevice, ObjectHandle, Storage};

struct Bench {
    phone: tempfile::TempDir,
    pc: tempfile::TempDir,
    storage: Storage,
    _device: MtpDevice,
}

async fn bench(fill: impl FnOnce(&Path)) -> Bench {
    let (phone, pc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fill(phone.path());
    let device = demo::open(phone.path()).await.unwrap();
    let storage = device.storages().await.unwrap().remove(0);
    Bench {
        phone,
        pc,
        storage,
        _device: device,
    }
}

async fn find(storage: &Storage, name: &str) -> ObjectHandle {
    let all = storage.list_objects(None).await.unwrap();
    all.iter()
        .find(|o| o.filename == name)
        .unwrap_or_else(|| panic!("{name} not on phone"))
        .handle
}

fn quiet(_: &str, _: u64, _: u64) {}

fn want(handle: ObjectHandle, path: impl Into<std::path::PathBuf>) -> Wanted {
    Wanted {
        handle,
        path: path.into(),
        twin: None,
    }
}

fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 % 251) as u8).collect()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn downloads_a_folder_tree_and_reports_progress() {
    let big = bytes(3 << 20);
    let b = bench(|p| {
        std::fs::create_dir_all(p.join("Trip/Day 1/empty")).unwrap();
        std::fs::write(p.join("Trip/big.bin"), &big).unwrap();
        std::fs::write(p.join("Trip/Day 1/ছবি.txt"), "hello").unwrap();
        std::fs::write(p.join("Trip/zero"), "").unwrap();
    })
    .await;
    let seen = Mutex::new(Vec::new());
    let report = |_: &str, done, total| seen.lock().unwrap().push((done, total));
    let numbers = Mutex::new(Vec::new());
    let cancel = CancelToken::new();
    let trip = find(&b.storage, "Trip").await;
    download(
        &b.storage,
        &[want(trip, b.pc.path().join("Trip"))],
        &Job {
            cancel: &cancel,
            report: &report,
            file: &|number, count| numbers.lock().unwrap().push((number, count)),
            paused: &NOT_PAUSED,
            kept: &|_| {},
            skip_hidden: false,
        },
    )
    .await
    .unwrap();
    // Each file says which one it is, so the window can show "File 2 of 3".
    assert_eq!(numbers.into_inner().unwrap(), [(1, 3), (2, 3), (3, 3)]);

    let trip = b.pc.path().join("Trip");
    assert_eq!(std::fs::read(trip.join("big.bin")).unwrap(), big);
    assert_eq!(
        std::fs::read_to_string(trip.join("Day 1/ছবি.txt")).unwrap(),
        "hello"
    );
    assert!(trip.join("Day 1/empty").is_dir());
    assert_eq!(std::fs::metadata(trip.join("zero")).unwrap().len(), 0);
    let seen = seen.into_inner().unwrap();
    let total = big.len() as u64 + 5;
    assert!(seen.iter().all(|&(_, t)| t == total));
    assert!(
        seen.windows(2).all(|w| w[0].0 <= w[1].0),
        "progress went backwards"
    );
    assert_eq!(seen.last().unwrap().0, total);
}

#[tokio::test]
async fn uploads_a_folder_tree() {
    let b = bench(|_| {}).await;
    let src = b.pc.path().join("Album");
    std::fs::create_dir_all(src.join("inner")).unwrap();
    let big = bytes(3 << 20);
    std::fs::write(src.join("inner/big.bin"), &big).unwrap();
    std::fs::write(src.join("a.txt"), "a").unwrap();
    std::fs::write(src.join("empty.txt"), "").unwrap();
    let cancel = CancelToken::new();
    let job = Job {
        cancel: &cancel,
        report: &quiet,
        file: &|_, _| {},
        paused: &NOT_PAUSED,
        kept: &|_| {},
        skip_hidden: false,
    };
    let made = upload(&b.storage, ObjectHandle::ROOT, &[src], SameName::Both, &job)
        .await
        .unwrap();
    assert_eq!((made.made.len(), made.copied, made.skipped), (1, 3, 0));
    let album = b.phone.path().join("Album");
    assert_eq!(std::fs::read(album.join("inner/big.bin")).unwrap(), big);
    assert_eq!(listing(&album), ["a.txt", "empty.txt", "inner"]);
}

#[tokio::test]
async fn nothing_is_ever_overwritten() {
    let b = bench(|p| std::fs::write(p.join("note.txt"), "phone").unwrap()).await;
    let local = b.pc.path().join("Note.txt");
    std::fs::write(&local, "computer").unwrap();
    let cancel = CancelToken::new();
    let job = Job {
        cancel: &cancel,
        report: &quiet,
        file: &|_, _| {},
        paused: &NOT_PAUSED,
        kept: &|_| {},
        skip_hidden: false,
    };

    let note = find(&b.storage, "note.txt").await;
    download(&b.storage, &[want(note, local.clone())], &job)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&local).unwrap(), "computer");
    assert_eq!(
        std::fs::read_to_string(b.pc.path().join("Note (1).txt")).unwrap(),
        "phone"
    );
    std::fs::remove_file(b.pc.path().join("Note (1).txt")).unwrap();

    upload(
        &b.storage,
        ObjectHandle::ROOT,
        &[local],
        SameName::Both,
        &job,
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(b.phone.path().join("note.txt")).unwrap(),
        "phone"
    );
    assert_eq!(
        std::fs::read_to_string(b.phone.path().join("Note (1).txt")).unwrap(),
        "computer"
    );
}

#[tokio::test]
async fn a_cancelled_copy_leaves_nothing_behind() {
    let b = bench(|p| std::fs::write(p.join("big.bin"), bytes(8 << 20)).unwrap()).await;
    let cancel = CancelToken::new();
    let report = |_: &str, done: u64, _: u64| {
        if done > 1 << 20 {
            cancel.cancel();
        }
    };
    let big = find(&b.storage, "big.bin").await;
    let result = download(
        &b.storage,
        &[want(big, b.pc.path().join("big.bin"))],
        &Job {
            cancel: &cancel,
            report: &report,
            file: &|_, _| {},
            paused: &NOT_PAUSED,
            kept: &|_| {},
            skip_hidden: false,
        },
    )
    .await;
    assert!(matches!(result, Err(Failure::Cancelled)), "{result:?}");
    assert!(listing(b.pc.path()).is_empty());

    let local = b.pc.path().join("up.bin");
    std::fs::write(&local, bytes(8 << 20)).unwrap();
    let cancel = CancelToken::new();
    let report = |_: &str, done: u64, _: u64| {
        if done > 1 << 20 {
            cancel.cancel();
        }
    };
    let result = upload(
        &b.storage,
        ObjectHandle::ROOT,
        &[local],
        SameName::Both,
        &Job {
            cancel: &cancel,
            report: &report,
            file: &|_, _| {},
            paused: &NOT_PAUSED,
            kept: &|_| {},
            skip_hidden: false,
        },
    )
    .await;
    assert!(matches!(result, Err(Failure::Cancelled)), "{result:?}");
    assert_eq!(listing(b.phone.path()), ["big.bin"]);
    // The connection still works afterwards.
    b.storage.list_objects(None).await.unwrap();
}

#[tokio::test]
async fn downloads_keep_the_modification_date() {
    // Recent, so that the zone offset is today's. Phones report whole seconds.
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(now - 3600);
    let b = bench(|p| {
        std::fs::File::create(p.join("old.txt"))
            .unwrap()
            .set_modified(date)
            .unwrap();
    })
    .await;
    let cancel = CancelToken::new();
    let old = find(&b.storage, "old.txt").await;
    download(
        &b.storage,
        &[want(old, b.pc.path().join("old.txt"))],
        &Job {
            cancel: &cancel,
            report: &quiet,
            file: &|_, _| {},
            paused: &NOT_PAUSED,
            kept: &|_| {},
            skip_hidden: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::metadata(b.pc.path().join("old.txt"))
            .unwrap()
            .modified()
            .unwrap(),
        date
    );
}

#[tokio::test]
async fn the_demo_phone_opens() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("demo");
    demo::prepare(&dir).unwrap();
    let device = demo::open(&dir).await.unwrap();
    let storage = device.storages().await.unwrap().remove(0);
    assert!(storage
        .list_objects(None)
        .await
        .unwrap()
        .iter()
        .any(|o| o.filename == "DCIM"));
}

/// A copy that was cut short is made again: only what is missing is copied.
#[tokio::test]
async fn copying_again_only_copies_what_is_missing() {
    let b = bench(|p| {
        std::fs::create_dir_all(p.join("Trip/Day 1")).unwrap();
        std::fs::write(p.join("Trip/a.txt"), "a").unwrap();
        std::fs::write(p.join("Trip/Day 1/b.txt"), "bb").unwrap();
        std::fs::write(p.join("Trip/Day 1/c.txt"), "ccc").unwrap();
    })
    .await;
    let cancel = CancelToken::new();
    let job = Job {
        cancel: &cancel,
        report: &quiet,
        file: &|_, _| {},
        paused: &NOT_PAUSED,
        kept: &|_| {},
        skip_hidden: false,
    };
    let trip = find(&b.storage, "Trip").await;
    let local = b.pc.path().join("Trip");
    let first = download(&b.storage, &[want(trip, &local)], &job)
        .await
        .unwrap();
    assert_eq!((first.copied, first.skipped), (3, 0));

    // One file is gone, and one is not the phone's file.
    std::fs::remove_file(local.join("Day 1/b.txt")).unwrap();
    std::fs::write(local.join("Day 1/c.txt"), "mine!").unwrap();
    // The Mac offers another name when the first is taken.
    let again = Wanted {
        handle: trip,
        path: b.pc.path().join("Trip 2"),
        twin: Some(local.clone()),
    };
    let second = download(&b.storage, &[again], &job).await.unwrap();
    assert_eq!((second.copied, second.skipped), (2, 1));
    assert_eq!(listing(b.pc.path()), ["Trip"]);
    assert_eq!(
        listing(&local.join("Day 1")),
        ["b.txt", "c (1).txt", "c.txt"]
    );
    assert_eq!(
        std::fs::read_to_string(local.join("Day 1/c.txt")).unwrap(),
        "mine!"
    );

    // The same the other way: the phone gets what it does not have yet.
    std::fs::write(local.join("new.txt"), "new").unwrap();
    std::fs::create_dir(local.join("More")).unwrap();
    std::fs::write(local.join("More/d.txt"), "d").unwrap();
    let up = upload(
        &b.storage,
        ObjectHandle::ROOT,
        &[local],
        SameName::Both,
        &job,
    )
    .await
    .unwrap();
    // a.txt, b.txt and the phone's own c.txt (now "c (1).txt") are there.
    assert_eq!((up.copied, up.skipped, up.made.len()), (4, 2, 1));
    assert_eq!(listing(b.phone.path()), ["Trip"]);
    let day = b.phone.path().join("Trip/Day 1");
    assert_eq!(listing(&day), ["b.txt", "c (1).txt", "c (2).txt", "c.txt"]);
    assert_eq!(
        std::fs::read_to_string(day.join("c (2).txt")).unwrap(),
        "mine!"
    );
    assert_eq!(std::fs::read_to_string(day.join("c.txt")).unwrap(), "ccc");
    assert_eq!(
        std::fs::read_to_string(b.phone.path().join("Trip/More/d.txt")).unwrap(),
        "d"
    );
}

#[tokio::test]
async fn one_bad_file_does_not_stop_the_others() {
    let b = bench(|_| {}).await;
    let good = b.pc.path().join("good.txt");
    std::fs::write(&good, "good").unwrap();
    let cancel = CancelToken::new();
    let job = Job {
        cancel: &cancel,
        report: &quiet,
        file: &|_, _| {},
        paused: &NOT_PAUSED,
        kept: &|_| {},
        skip_hidden: false,
    };
    let paths = [b.pc.path().join("missing.txt"), good];
    let out = upload(&b.storage, ObjectHandle::ROOT, &paths, SameName::Both, &job)
        .await
        .unwrap();
    assert_eq!((out.copied, out.failed.len()), (1, 1));
    assert_eq!(out.failed[0].0, "missing.txt");
    assert_eq!(listing(b.phone.path()), ["good.txt"]);
}

fn plain<'a>(cancel: &'a CancelToken) -> Job<'a> {
    Job {
        cancel,
        report: &quiet,
        file: &|_, _| {},
        paused: &NOT_PAUSED,
        kept: &|_| {},
        skip_hidden: false,
    }
}

#[tokio::test]
async fn a_download_goes_on_from_the_half_that_is_there() {
    let big = bytes(3 << 20);
    let b = bench(|p| std::fs::write(p.join("film.bin"), &big).unwrap()).await;
    let film = find(&b.storage, "film.bin").await;
    let local = b.pc.path().join("film.bin");
    // What an earlier try left: the first part of the file, under the name
    // that such halves get.
    let part =
        b.pc.path()
            .join(format!("film.bin.{}.droidferry-part", big.len()));
    std::fs::write(&part, &big[..1_000_000]).unwrap();
    let cancel = CancelToken::new();
    let seen = Mutex::new(Vec::new());
    let report = |_: &str, done, _| seen.lock().unwrap().push(done);
    let job = Job {
        report: &report,
        ..plain(&cancel)
    };
    let out = download(&b.storage, &[want(film, &local)], &job)
        .await
        .unwrap();
    assert_eq!(out.copied, 1);
    assert_eq!(std::fs::read(&local).unwrap(), big);
    assert_eq!(listing(b.pc.path()), ["film.bin"]);
    // It began where the half ended, not at the start.
    assert_eq!(seen.lock().unwrap().first(), Some(&1_000_000));
}

#[tokio::test]
async fn a_paused_download_keeps_its_half_and_a_cancelled_one_does_not() {
    let big = bytes(8 << 20);
    let b = bench(|p| std::fs::write(p.join("film.bin"), &big).unwrap()).await;
    let film = find(&b.storage, "film.bin").await;
    let local = b.pc.path().join("film.bin");
    for pause in [true, false] {
        let cancel = CancelToken::new();
        let paused = std::sync::atomic::AtomicBool::new(pause);
        // Stop as soon as something has arrived.
        let report = |_: &str, done, _| {
            if done > 0 {
                cancel.cancel();
            }
        };
        let kept = Mutex::new(Vec::new());
        let keep = |part: &Path| kept.lock().unwrap().push(part.to_owned());
        let job = Job {
            report: &report,
            paused: &paused,
            kept: &keep,
            ..plain(&cancel)
        };
        let result = download(&b.storage, &[want(film, &local)], &job).await;
        assert!(matches!(result, Err(Failure::Cancelled)));
        assert!(!local.exists());
        assert_eq!(kept.lock().unwrap().len(), usize::from(pause));
        assert_eq!(listing(b.pc.path()).len(), usize::from(pause));
        if pause {
            // And the next try makes the file whole.
            let cancel = CancelToken::new();
            let out = download(&b.storage, &[want(film, &local)], &plain(&cancel))
                .await
                .unwrap();
            assert_eq!(out.copied, 1);
            assert_eq!(std::fs::read(&local).unwrap(), big);
            std::fs::remove_file(&local).unwrap();
        }
    }
}

#[tokio::test]
async fn a_dropped_file_can_replace_one_of_its_name_or_be_left_out() {
    let b = bench(|p| {
        std::fs::write(p.join("note.txt"), "old").unwrap();
        std::fs::create_dir(p.join("Docs")).unwrap();
        std::fs::write(p.join("Docs/note.txt"), "old inside").unwrap();
    })
    .await;
    let note = b.pc.path().join("note.txt");
    std::fs::write(&note, "new and longer").unwrap();
    let docs = b.pc.path().join("Docs");
    std::fs::create_dir(&docs).unwrap();
    std::fs::write(docs.join("note.txt"), "new and longer inside").unwrap();
    let cancel = CancelToken::new();
    let job = plain(&cancel);
    let on_phone = |name: &str| std::fs::read_to_string(b.phone.path().join(name)).unwrap();
    let paths = [note, docs];

    let skip = upload(&b.storage, ObjectHandle::ROOT, &paths, SameName::Skip, &job)
        .await
        .unwrap();
    // Only the dropped file itself is left out; what is in a folder is kept
    // next to the file that is there.
    assert_eq!((skip.copied, skip.skipped), (1, 1));
    assert_eq!(on_phone("note.txt"), "old");
    assert_eq!(
        listing(&b.phone.path().join("Docs")),
        ["note (1).txt", "note.txt"]
    );

    let replace = upload(
        &b.storage,
        ObjectHandle::ROOT,
        &paths[..1],
        SameName::Replace,
        &job,
    )
    .await
    .unwrap();
    assert_eq!((replace.copied, replace.skipped), (1, 0));
    assert_eq!(on_phone("note.txt"), "new and longer");
    assert_eq!(listing(b.phone.path()), ["Docs", "note.txt"]);
}

#[tokio::test]
async fn an_import_leaves_out_what_the_phone_hides() {
    let b = bench(|p| {
        std::fs::create_dir_all(p.join("DCIM/Camera")).unwrap();
        std::fs::create_dir_all(p.join("DCIM/.thumbnails")).unwrap();
        std::fs::write(p.join("DCIM/Camera/a.jpg"), "a").unwrap();
        std::fs::write(p.join("DCIM/Camera/.nomedia"), "").unwrap();
        std::fs::write(p.join("DCIM/.thumbnails/1.jpg"), "t").unwrap();
    })
    .await;
    let dcim = find(&b.storage, "DCIM").await;
    let local = b.pc.path().join("DCIM");
    let cancel = CancelToken::new();
    let job = Job {
        skip_hidden: true,
        ..plain(&cancel)
    };
    let first = download(&b.storage, &[want(dcim, &local)], &job)
        .await
        .unwrap();
    assert_eq!(first.copied, 1);
    assert_eq!(listing(&local), ["Camera"]);
    assert_eq!(listing(&local.join("Camera")), ["a.jpg"]);
    // A new photo on the phone: the next import brings only that one.
    std::fs::write(b.phone.path().join("DCIM/Camera/b.jpg"), "b").unwrap();
    let second = download(&b.storage, &[want(dcim, &local)], &job)
        .await
        .unwrap();
    assert_eq!((second.copied, second.skipped), (1, 1));
}
