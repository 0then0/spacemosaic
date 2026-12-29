use super::*;
#[test]
fn failed_preferences_writes_are_throttled_and_recover() {
    let files = preferences::tests::Fixture::new();
    std::fs::write(files.path(), b"blocking parent").unwrap();
    let destination = files.path().join("settings.json");
    let mut app = ExplorerApp::empty();
    app.preferences_path = Some(destination.clone());
    app.appearance = Appearance::Dark;
    app.persist_preferences(false);
    assert!(app.preferences_write_failed);
    let failed_at = app.last_preferences_write;
    for _ in 0..5 {
        app.persist_preferences(false);
    }
    assert_eq!(app.last_preferences_write, failed_at);
    let context = egui::Context::default();
    let output = frame(&mut app, &context, vec![]);
    assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text()==i18n::text(app.language,"preferences_save_failed"))));
    std::fs::remove_file(files.path()).unwrap();
    app.last_preferences_write = Instant::now() - Duration::from_secs(2);
    app.persist_preferences(false);
    assert!(!app.preferences_write_failed);
    assert_eq!(Preferences::load(&destination).appearance, Appearance::Dark);
}
#[test]
fn unknown_sizes_never_look_like_verified_empty_objects_in_any_language() {
    for language in 0..i18n::TAGS.len() {
        assert_eq!(
            measure(language, scan::Measure::default()),
            i18n::bytes(language, 0)
        );
        let unknown = measure(
            language,
            scan::Measure {
                unknown: 1,
                ..Default::default()
            },
        );
        assert!(unknown.starts_with(i18n::text(language, "unknown")));
        assert!(!unknown.contains(&i18n::bytes(language, 0)));
        assert_eq!(
            measure(
                language,
                scan::Measure {
                    known: 125739,
                    ..Default::default()
                }
            ),
            i18n::bytes(language, 125739)
        );
        assert!(
            measure(
                language,
                scan::Measure {
                    known: 10,
                    unknown: 1,
                    ..Default::default()
                }
            )
            .starts_with(&i18n::bytes(language, 10))
        );
    }
}
#[test]
fn incomplete_directory_explains_the_limit_and_can_be_scanned_separately() {
    let files = preferences::tests::Fixture::new();
    let directory = files.path().with_extension("directory");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("payload"), vec![1; 125739]).unwrap();
    let mut app = fixture();
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    result.nodes.truncate(2);
    result.limited = true;
    result.limit_reason = Some(scan::LimitReason::MemoryLimit);
    for node in &mut result.nodes {
        node.complete = false;
        node.logical = scan::Measure {
            unknown: 1,
            ..Default::default()
        };
    }
    result.nodes[1].path = Some(directory.clone());
    app.navigation.directory = 1;
    app.navigation.selected = Some(1);
    let context = egui::Context::default();
    context.set_fonts(crate::fonts::definitions());
    theme::install(&context);
    for _ in 0..3 {
        frame(&mut app, &context, vec![]);
    }
    let output = context.run_ui(egui::RawInput::default(), |ui| app.details(ui));
    let mut output = output;
    output.textures_delta.clear();
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text()==i18n::text(0,"scan_memory_limit"))));
    let pos = text_position(&output, i18n::text(0, "scan_folder_separately"));
    for pressed in [true, false] {
        let mut output = context.run_ui(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
                ..Default::default()
            },
            |ui| app.details(ui),
        );
        output.textures_delta.clear();
    }
    assert_eq!(app.scope.as_ref(), Some(&directory));
    let deadline = Instant::now() + Duration::from_secs(2);
    let result = loop {
        if let Some(result) = app.job.as_ref().and_then(scan::Job::take) {
            break result;
        }
        assert!(Instant::now() < deadline, "separate scan did not finish");
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(result.nodes[0].logical.known, 125739);
    assert!(result.nodes[0].complete);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn file_details(app: &mut ExplorerApp, context: &egui::Context, index: usize) -> egui::FullOutput {
    app.select(index);
    let mut output = context.run_ui(egui::RawInput::default(), |ui| app.details(ui));
    output.textures_delta.clear();
    output
}

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
#[test]
fn hard_link_details_follow_the_current_scan_and_are_unavailable_in_snapshots() {
    let (_files, work) = files_directory("hard-link-details");
    let root = work.join("scope");
    let left = root.join("left");
    let right = root.join("right");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::create_dir_all(&right).unwrap();
    let original = left.join("original%20name.bin");
    let alias = right.join("alias.bin");
    std::fs::write(&original, b"shared").unwrap();
    std::fs::hard_link(&original, &alias).unwrap();

    let context = egui::Context::default();
    context.set_fonts(crate::fonts::definitions());
    theme::install(&context);
    let mut app = ExplorerApp::empty();
    app.language = 0;
    let wait_for_scan = |app: &mut ExplorerApp| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.job.is_some() {
            assert!(Instant::now() < deadline, "scan did not finish");
            app.poll(&context);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let index = |app: &ExplorerApp, name| {
        app.result
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .position(|node| node.name == name)
            .unwrap()
    };

    app.start(root);
    wait_for_scan(&mut app);
    for name in ["original%20name.bin", "alias.bin"] {
        let selected = index(&app, name);
        let output = file_details(&mut app, &context, selected);
        text_position(&output, "Found 2 of 2 links.");
        text_position(&output, original.to_str().unwrap());
        text_position(&output, alias.to_str().unwrap());
        let selected_path = if name == "alias.bin" {
            &alias
        } else {
            &original
        };
        let labels = output.shapes.iter().filter(|shape| {
            matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text() == selected_path.to_str().unwrap())
        });
        assert_eq!(
            labels.count(),
            2,
            "details and group must show the same selected path"
        );
    }
    let snapshot = write_snapshot(&work, "full.json", app.result.as_deref().unwrap());

    app.start(left);
    assert!(app.result.is_none() && app.live.is_none() && app.navigation.selected.is_none());
    wait_for_scan(&mut app);
    let selected = index(&app, "original%20name.bin");
    let output = file_details(&mut app, &context, selected);
    text_position(&output, "Found 1 of 2 links.");
    text_position(&output, i18n::text(0, "hard_link_unknown_paths"));
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text() == alias.to_str().unwrap())));

    app.open_result(snapshot);
    settle(&mut app, &context, egui::vec2(1180.0, 900.0));
    assert_eq!(app.view, View::Saved);
    let selected = index(&app, "original%20name.bin");
    let output = file_details(&mut app, &context, selected);
    text_position(&output, i18n::text(0, "hard_link_unavailable"));
}

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
#[test]
fn hard_link_details_report_the_scan_limit_and_count_paths_beyond_the_display_limit() {
    let (_files, root) = files_directory("many-hard-links");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("0.bin"), [1]).unwrap();
    for index in 1..18 {
        std::fs::hard_link(root.join("0.bin"), root.join(format!("{index}.bin"))).unwrap();
    }
    let scan = |node_limit| {
        Arc::new(scan::scan(
            &root,
            scan::Options {
                node_limit,
                ..Default::default()
            },
            &std::sync::atomic::AtomicBool::new(false),
            &std::sync::Mutex::new(scan::Progress::default()),
        ))
    };
    let result = scan(usize::MAX);
    let group = result.hard_link_groups.as_ref().unwrap().get(1).unwrap();
    let first_omitted = result.nodes[group.nodes[16]].locator.clone();
    let context = egui::Context::default();
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.set_displayed(Some(result));
    let output = file_details(&mut app, &context, 1);
    text_position(&output, "Found 18 of 18 links.");
    text_position(&output, "Showing the first 16 paths.");
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.text() == first_omitted)));

    app.set_displayed(Some(scan(2)));
    let output = file_details(&mut app, &context, 1);
    text_position(&output, "Found 1 of 18 links.");
    text_position(&output, i18n::text(0, "scan_node_limit"));
}

#[test]
fn settings_save_immediately_and_shutdown_flushes_pending_window_changes() {
    let files = preferences::tests::Fixture::new();
    let mut app = ExplorerApp::empty();
    app.preferences_path = Some(files.path());
    app.appearance = Appearance::Light;
    app.preferences.language = Some("fr".into());
    app.persist_preferences(false);
    let saved = Preferences::load(&files.path());
    assert_eq!(saved.language.as_deref(), Some("fr"));
    assert_eq!(saved.appearance, Appearance::Light);
    app.preferences.window = Some(crate::preferences::WindowState {
        position: Some([240, 160]),
        size: [900.0, 640.0],
        maximized: false,
    });
    app.last_preferences_write = Instant::now();
    app.persist_preferences(false);
    assert_eq!(Preferences::load(&files.path()).window, None);
    let expected = app.preferences.clone();
    drop(app);
    assert_eq!(Preferences::load(&files.path()), expected);
}
fn fixture() -> ExplorerApp {
    let mut app = ExplorerApp::empty();
    let nodes = [
        (None, "Scope", Kind::Directory, 120),
        (Some(0), "Photos", Kind::Directory, 100),
        (Some(1), "Trips", Kind::Directory, 100),
        (Some(2), "image.jpg", Kind::File, 100),
        (Some(0), "notes.txt", Kind::File, 20),
    ]
    .into_iter()
    .map(|(parent, name, kind, known)| scan::Node {
        parent,
        name: name.into(),
        locator: name.into(),
        native_locator: name.into(),
        kind,
        logical: scan::Measure {
            known,
            ..Default::default()
        },
        allocated: scan::Measure::default(),
        complete: true,
        hard_link: false,
        error: None,
        listing_complete: None,
        path: None,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        modified: None,
    })
    .collect();
    app.result = Some(Arc::new(ScanResult {
        schema_version: 1,
        started_unix_seconds: 0,
        elapsed_millis: 1,
        scope: "Scope".into(),
        cancelled: false,
        limited: false,
        limit_reason: None,
        memory: None,
        cross_filesystems: false,
        errors: 0,
        scope_identity: None,
        app_version: None,
        hard_link_groups: None,
        exclusions: Vec::new(),
        nodes,
    }));
    app.language = 0;
    app.phone_home = false;
    app
}
fn frame(
    app: &mut ExplorerApp,
    context: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    frame_at(app, context, events, egui::vec2(1180.0, 900.0))
}
fn frame_at(
    app: &mut ExplorerApp,
    context: &egui::Context,
    events: Vec<egui::Event>,
    size: egui::Vec2,
) -> egui::FullOutput {
    let mut output = context.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ui| app.draw(ui),
    );
    output.textures_delta.clear();
    output
}
fn text_position(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing rendered text: {label}"))
}
fn click(app: &mut ExplorerApp, context: &egui::Context, pos: egui::Pos2) -> egui::FullOutput {
    for pressed in [true, false] {
        frame(
            app,
            context,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    frame(app, context, vec![])
}
#[test]
fn phone_actions_live_in_more_and_export_formats_remain_available() {
    for language in 0..i18n::TAGS.len() {
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        let mut app = fixture();
        app.language = language;
        let size = egui::vec2(360.0, 800.0);
        for _ in 0..4 {
            frame_at(&mut app, &context, vec![], size);
        }
        let output = frame_at(&mut app, &context, vec![], size);
        let pos = text_position(&output, i18n::text(language, "phone_more"));
        for pressed in [true, false] {
            frame_at(
                &mut app,
                &context,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
                size,
            );
        }
        assert_eq!(app.phone_overlay, Some(PhoneOverlay::Actions));
        let output = frame_at(&mut app, &context, vec![], size);
        for key in ["rescan", "export_json", "export_csv"] {
            let pos = text_position(&output, i18n::text(language, key));
            assert!(pos.x >= 0.0 && pos.x < size.x && pos.y < size.y);
        }
    }
}
fn phone_click(app: &mut ExplorerApp, context: &egui::Context, label: &str) {
    let size = egui::vec2(360.0, 800.0);
    let output = frame_at(app, context, vec![], size);
    let pos = text_position(&output, label);
    for pressed in [true, false] {
        frame_at(
            app,
            context,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
            size,
        );
    }
}
#[test]
fn phone_folder_navigation_map_selection_and_back_preserve_the_result() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    let result = app.result.clone().unwrap();
    for _ in 0..4 {
        frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    }
    phone_click(&mut app, &context, "Photos");
    assert_eq!(
        app.navigation.directory, 1,
        "folders open with a single tap"
    );
    assert_eq!(app.navigation.selected, Some(1));
    phone_click(&mut app, &context, "Map");
    assert_eq!(app.phone_view, PhoneView::Map);
    let output = frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    let color = tile_color(Some(&result.nodes[2]));
    let rect = output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == color => Some(r.rect),
            _ => None,
        })
        .expect("visible map tile");
    for pressed in [true, false] {
        frame_at(
            &mut app,
            &context,
            vec![
                egui::Event::PointerMoved(rect.center()),
                egui::Event::PointerButton {
                    pos: rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
            egui::vec2(360.0, 800.0),
        );
    }
    assert_eq!(app.navigation.selected, Some(2));
    assert_eq!(app.phone_overlay, Some(PhoneOverlay::Details));
    app.phone_back();
    assert_eq!(app.phone_overlay, None);
    app.phone_back();
    assert_eq!(app.navigation.directory, 0);
    app.phone_back();
    assert!(app.phone_home);
    assert!(!app.phone_back(), "Back on Home is left to the platform");
    assert!(Arc::ptr_eq(&result, app.result.as_ref().unwrap()));
    phone_click(&mut app, &context, "Continue exploring");
    assert!(!app.phone_home);
    assert_eq!(app.phone_view, PhoneView::Map);
}
#[test]
fn phone_filter_opens_file_type_statistics_and_map_returns_to_folders() {
    for initial_view in [PhoneView::List, PhoneView::Map] {
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        let mut app = fixture();
        app.extensions = app.result.as_ref().unwrap().extensions();
        app.phone_view = initial_view;
        app.search.query = "old search".into();
        app.phone_overlay = Some(PhoneOverlay::Filter);
        for _ in 0..4 {
            frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
        }
        phone_click(&mut app, &context, "File types");
        assert!(app.navigation.page == Page::Extensions);
        assert_eq!(app.phone_view, PhoneView::List);
        assert!(app.search.query.is_empty());
        let output = frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
        assert!(
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="jpg"))
        );
        assert!(
            !output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == i18n::text(0, "search_hint"))),
            "File types must not expose an inactive search field"
        );
        phone_click(&mut app, &context, "Map");
        assert!(app.navigation.page == Page::Directory);
        assert_eq!(app.phone_view, PhoneView::Map);
    }
}
#[test]
fn phone_viewport_keeps_content_visible_in_all_languages_themes_and_large_text() {
    for language in 0..i18n::TAGS.len() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let context = egui::Context::default();
            theme::install(&context);
            context.set_fonts(crate::fonts::definitions());
            context.set_theme(appearance.preference());
            let mut app = fixture();
            app.language = language;
            for (size, zoom) in [
                (egui::vec2(360.0, 800.0), 1.0),
                (egui::vec2(360.0, 800.0), 1.6),
                (egui::vec2(800.0, 400.0), 1.0),
            ] {
                context.set_zoom_factor(zoom);
                for view in [PhoneView::List, PhoneView::Map] {
                    app.phone_view = view;
                    for _ in 0..4 {
                        frame_at(&mut app, &context, vec![], size);
                    }
                    let output = frame_at(&mut app, &context, vec![], size);
                    let screen = context.content_rect();
                    for key in ["phone_list", "phone_map", "phone_more"] {
                        let pos = text_position(&output, i18n::text(language, key));
                        assert!(
                            screen.contains(pos),
                            "{key} offscreen: {language}, {size:?}, {zoom}"
                        );
                    }
                    if view == PhoneView::List {
                        let pos = text_position(&output, "Photos");
                        assert!(
                            pos.y < screen.height() * 0.65,
                            "content pushed below controls: {language}, {size:?}, zoom {zoom}, {pos:?}, {screen:?}"
                        );
                        assert!(screen.contains(pos));
                    } else {
                        let color = tile_color(Some(&app.result.as_ref().unwrap().nodes[1]));
                        let rect = output
                            .shapes
                            .iter()
                            .find_map(|s| match &s.shape {
                                egui::Shape::Rect(r) if r.fill == color => {
                                    Some(r.rect.intersect(s.clip_rect))
                                }
                                _ => None,
                            })
                            .expect("map visible without scrolling");
                        assert!(
                            rect.height() > screen.height() * 0.25,
                            "map squeezed: {rect:?}, {screen:?}"
                        );
                        assert!(
                            rect.bottom()
                                <= text_position(&output, i18n::text(language, "phone_map")).y
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn phone_rows_align_names_and_proportions_use_the_selected_size_measure() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    context.set_theme(Appearance::Light.preference());
    let mut app = fixture();
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    for (index, known) in [(0, 1000), (1, 100), (4, 900)] {
        result.nodes[index].allocated = scan::Measure {
            known,
            ..Default::default()
        };
    }
    app.allocated = true;
    for _ in 0..4 {
        frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    }
    let output = frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    let x = |name: &str| {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => Some(t.pos.x),
                _ => None,
            })
            .unwrap()
    };
    assert!(
        (x("Photos") - x("notes.txt")).abs() < 1.0,
        "row names must share a left edge"
    );
    let fill = theme::accent(false).gamma_multiply(0.12);
    let widths: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == fill => Some(r.rect.width()),
            _ => None,
        })
        .collect();
    assert_eq!(widths.len(), 2);
    assert!(
        (widths[0] / widths[1] - 9.0).abs() < 0.01,
        "bars must use allocated bytes, not logical bytes"
    );
}
#[test]
fn phone_back_during_scan_cancels_without_entering_invisible_home() {
    let files = preferences::tests::Fixture::new();
    let mut app = ExplorerApp::empty();
    app.start(files.path().parent().unwrap().to_owned());
    assert!(!app.phone_home);
    assert!(app.phone_back());
    assert!(
        !app.phone_home,
        "progress remains visible until the partial result arrives"
    );
}
#[test]
fn settings_close_stays_inside_safe_area_after_rotation_and_large_text() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        context.set_theme(appearance.preference());
        let mut app = fixture();
        app.language = 1;
        app.settings_open = true;
        for (size, top, bottom, zoom) in [
            (egui::vec2(412.0, 915.0), 32.0, 88.0, 1.0),
            (egui::vec2(915.0, 412.0), 24.0, 74.0, 1.0),
            (egui::vec2(412.0, 915.0), 32.0, 88.0, 1.6),
        ] {
            context.set_zoom_factor(zoom);
            let size = size / zoom;
            let top = top / zoom;
            let bottom = bottom / zoom;
            for _ in 0..4 {
                let mut output = context.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        safe_area_insets: Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                            top,
                            bottom,
                            ..Default::default()
                        })),
                        ..Default::default()
                    },
                    |ui| app.draw(ui),
                );
                output.textures_delta.clear();
            }
            let window =
                egui::containers::AreaState::load(&context, egui::Id::unique("settings-window"))
                    .unwrap();
            assert!(
                window.rect().top() >= top,
                "settings title is under the status bar"
            );
            assert!(
                window.rect().right() <= size.x,
                "settings close is off screen"
            );
        }
        // Feed Escape through a real frame rather than mutating widget state.
        frame_at(
            &mut app,
            &context,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            egui::vec2(412.0, 915.0),
        );
        assert!(!app.settings_open);
    }
}
#[test]
fn file_type_headers_sort_each_column_in_both_directions_without_rescanning() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    app.navigation.page = Page::Extensions;
    app.extensions = [("txt", 2, 20), ("jpg", 5, 10), ("", 1, 30), ("zip", 3, 20)]
        .into_iter()
        .map(|(name, count, known)| {
            (
                name.into(),
                count,
                scan::Measure {
                    known,
                    ..Default::default()
                },
            )
        })
        .collect();
    app.sort_extensions();
    let result = app.result.clone().unwrap();
    for (column, descending, expected) in [
        (ExtensionColumn::Name, false, ["", "jpg", "txt", "zip"]),
        (ExtensionColumn::Name, true, ["zip", "txt", "jpg", ""]),
        (ExtensionColumn::Size, true, ["", "txt", "zip", "jpg"]),
        (ExtensionColumn::Size, false, ["jpg", "txt", "zip", ""]),
        (ExtensionColumn::Files, true, ["jpg", "zip", "txt", ""]),
        (ExtensionColumn::Files, false, ["", "txt", "zip", "jpg"]),
    ] {
        for _ in 0..3 {
            frame(&mut app, &context, vec![]);
        }
        let output = frame(&mut app, &context, vec![]);
        let heading = i18n::text(0, column.key());
        let label = if app.extension_sort.0 == column {
            format!("{heading} {}", if app.extension_sort.1 { "↓" } else { "↑" })
        } else {
            heading.to_owned()
        };
        let position = text_position(&output, &label);
        click(&mut app, &context, position);
        assert_eq!(app.extension_sort, (column, descending));
        assert_eq!(
            app.extensions
                .iter()
                .map(|row| row.0.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(Arc::ptr_eq(app.result.as_ref().unwrap(), &result));
        assert!(app.job.is_none());
    }
}
#[test]
fn file_type_sorting_preserves_unknown_sizes_and_orders_overflow_explicitly() {
    let mut app = fixture();
    let unknown = scan::Measure {
        unknown: 2,
        ..Default::default()
    };
    app.extensions = vec![
        ("unknown".into(), 2, unknown),
        ("empty".into(), 1, scan::Measure::default()),
        (
            "large".into(),
            3,
            scan::Measure {
                known: u64::MAX,
                ..Default::default()
            },
        ),
        (
            "overflow".into(),
            4,
            scan::Measure {
                known: u64::MAX,
                overflow: true,
                ..Default::default()
            },
        ),
    ];
    app.sort_extensions();
    assert_eq!(
        app.extensions
            .iter()
            .map(|row| row.0.as_str())
            .collect::<Vec<_>>(),
        ["overflow", "large", "empty", "unknown"]
    );
    app.extension_sort.1 = false;
    app.sort_extensions();
    assert_eq!(
        app.extensions
            .iter()
            .map(|row| row.0.as_str())
            .collect::<Vec<_>>(),
        ["empty", "unknown", "large", "overflow"]
    );
    assert_eq!(app.extensions[1].2, unknown);
}
#[test]
fn extension_columns_do_not_move_when_long_names_scroll_into_view() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    app.navigation.page = Page::Extensions;
    app.extensions = (0..200)
        .map(|i| {
            (
                if i < 12 {
                    format!("ext{i}")
                } else {
                    "long-extension-".repeat(40)
                },
                10,
                scan::Measure {
                    known: 4096,
                    ..Default::default()
                },
            )
        })
        .collect();
    for _ in 0..5 {
        frame(&mut app, &context, vec![]);
    }
    let first = frame(&mut app, &context, vec![]);
    let size_x = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == i18n::bytes(0, 4096) => {
                    Some(text.pos.x)
                }
                _ => None,
            })
            .expect("missing extension sizes")
    };
    let before = size_x(&first);
    frame(
        &mut app,
        &context,
        vec![
            egui::Event::PointerMoved(egui::pos2(300.0, 450.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                source: egui::MouseWheelSource::Unknown,
                delta: egui::vec2(0.0, -900.0),
                phase: egui::TouchPhase::Move,
                modifiers: Default::default(),
            },
        ],
    );
    for _ in 0..16 {
        frame(&mut app, &context, vec![]);
    }
    let after = frame(&mut app, &context, vec![]);
    assert!(after.shapes.iter().any(|shape| matches!(&shape.shape,egui::Shape::Text(text) if text.galley.text().contains("long-extension-"))));
    assert!(
        (size_x(&after) - before).abs() < 1.0,
        "extension size column moved while scrolling"
    );
}
#[test]
fn map_divider_is_visible_and_draggable_in_both_themes() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        context.set_theme(appearance.preference());
        let mut app = fixture();
        for _ in 0..12 {
            frame(&mut app, &context, vec![]);
        }
        let output = frame(&mut app, &context, vec![]);
        let grip = text_position(&output, i18n::text(0, "resize_map"));
        let panel_id = app.map_panel_id.unwrap();
        let state = || egui::containers::panel::PanelState::load(&context, panel_id).unwrap();
        let before = state().size().y;
        frame(
            &mut app,
            &context,
            vec![
                egui::Event::PointerMoved(grip),
                egui::Event::PointerButton {
                    pos: grip,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
        );
        frame(
            &mut app,
            &context,
            vec![egui::Event::PointerMoved(grip + egui::vec2(0.0, 40.0))],
        );
        frame(
            &mut app,
            &context,
            vec![egui::Event::PointerButton {
                pos: grip + egui::vec2(0.0, 40.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        );
        assert!(
            (state().size().y - before).abs() > 20.0,
            "divider drag did not resize map"
        );
    }
}
#[test]
fn language_popup_stays_open_and_selects_a_language_in_settings() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let files = preferences::tests::Fixture::new();
    let mut app = ExplorerApp::empty();
    app.preferences_path = Some(files.path());
    app.language = 0;
    frame(&mut app, &context, vec![]);
    let output = frame(&mut app, &context, vec![]);
    let pos = text_position(&output, "Settings");
    click(&mut app, &context, pos);
    let output = frame(&mut app, &context, vec![]);
    assert!(app.settings_open);
    let pos = text_position(&output, "Dark");
    click(&mut app, &context, pos);
    let output = frame(&mut app, &context, vec![]);
    let pos = text_position(&output, "System (en)");
    click(&mut app, &context, pos);
    let output = frame(&mut app, &context, vec![]);
    let pos = text_position(&output, "ru");
    click(&mut app, &context, pos);
    assert_eq!(app.language, 1);
    assert!(app.settings_open);
    drop(app);
    let restored_context = egui::Context::default();
    let restored = ExplorerApp::new_with_preferences(
        &eframe::CreationContext::_new_kittest(restored_context.clone()),
        Some(files.path()),
    );
    assert_eq!(restored.language, 1);
    assert_eq!(restored.appearance, Appearance::Dark);
    assert_eq!(restored.preferences.language.as_deref(), Some("ru"));
    assert_eq!(restored_context.theme(), egui::Theme::Dark);
}
#[test]
fn tree_expansion_sorting_and_map_selection_preserve_hierarchy() {
    let mut app = fixture();
    app.refresh_rows();
    assert_eq!(app.tree.rows, vec![(0, 0), (1, 1), (4, 1)]);
    app.select(3);
    app.refresh_rows();
    assert_eq!(app.tree.rows, vec![(0, 0), (1, 1), (2, 2), (3, 3), (4, 1)]);
    app.tree.expanded.remove(&1);
    app.dirty = true;
    app.refresh_rows();
    assert_eq!(app.tree.rows.len(), 3);
    assert_eq!(app.navigation.selected, Some(3));
    app.sort = Sort::Name;
    app.dirty = true;
    app.refresh_rows();
    assert_eq!(app.tree.rows[1].0, 4);
    assert_eq!(app.map.objects.iter().flatten().count(), 2);
    app.navigate(1);
    app.refresh_rows();
    assert_eq!(app.tree.rows[0], (1, 0));
    app.back();
    assert_eq!(app.navigation.directory, 0);
}
#[test]
fn desktop_tree_stays_above_map_with_both_visible() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    frame(&mut app, &context, vec![]);
    for _ in 0..12 {
        frame(&mut app, &context, vec![]);
    }
    let output = frame(&mut app, &context, vec![]);
    let panel =
        egui::containers::panel::PanelState::load(&context, app.map_panel_id.unwrap()).unwrap();
    assert!(
        panel.size().y >= 200.0,
        "map panel shrank: {:?}",
        panel.size()
    );
    let tree = text_position(&output, "CONTENTS");
    let map = text_position(&output, "SPACE MAP");
    assert!(tree.y < map.y);
    assert!(map.y < 800.0);
}
#[test]
fn result_rows_do_not_overlap_map_after_resize_or_text_scaling() {
    for language in 0..i18n::TAGS.len() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let context = egui::Context::default();
            theme::install(&context);
            context.set_fonts(crate::fonts::definitions());
            context.set_theme(appearance.preference());
            let mut app = fixture();
            app.language = language;
            app.select(3);
            for (size, zoom) in [
                (egui::vec2(1180.0, 900.0), 1.0),
                (egui::vec2(744.0, 684.0), 1.0),
                (egui::vec2(1180.0, 900.0), 1.6),
            ] {
                context.set_zoom_factor(zoom);
                for _ in 0..4 {
                    frame_at(&mut app, &context, vec![], size);
                }
                let mut output = frame_at(&mut app, &context, vec![], size);
                let folder_color = tile_color(Some(&app.result.as_ref().unwrap().nodes[1]));
                let map_position = |output: &egui::FullOutput| {
                    output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text)
                            if text.galley.text() == i18n::text(language, "treemap") =>
                        {
                            Some(text.pos.y)
                        }
                        egui::Shape::Rect(rect) if rect.fill == folder_color => {
                            Some(rect.rect.top())
                        }
                        _ => None,
                    })
                };
                if map_position(&output).is_none() {
                    for _ in 0..8 {
                        output = frame_at(
                            &mut app,
                            &context,
                            vec![
                                egui::Event::PointerMoved(egui::pos2(24.0, size.y / zoom - 40.0)),
                                egui::Event::MouseWheel {
                                    unit: egui::MouseWheelUnit::Point,
                                    source: egui::MouseWheelSource::Unknown,
                                    phase: egui::TouchPhase::Move,
                                    delta: egui::vec2(0.0, -180.0),
                                    modifiers: Default::default(),
                                },
                            ],
                            size,
                        );
                        if map_position(&output).is_some() {
                            break;
                        }
                    }
                }
                let map_y = map_position(&output).unwrap_or_else(|| {
                    panic!("map is unreachable: {size:?}, zoom {zoom}, language {language}")
                });
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape
                        && ["Scope", "Photos", "Trips", "notes.txt"].contains(&text.galley.text())
                    {
                        let bounds = egui::Rect::from_min_size(text.pos, text.galley.size())
                            .intersect(shape.clip_rect);
                        if bounds.is_positive() {
                            assert!(
                                bounds.bottom() < map_y,
                                "tree overlaps map: {size:?}, zoom {zoom}, language {language}, {bounds:?} >= {map_y}"
                            );
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn selected_tree_row_has_a_background_without_hover() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    app.select(3);
    for _ in 0..3 {
        frame(&mut app, &context, vec![]);
    }
    let output = frame(
        &mut app,
        &context,
        vec![egui::Event::PointerMoved(egui::Pos2::ZERO)],
    );
    let text = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "image.jpg" => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            _ => None,
        })
        .next_back()
        .unwrap();
    let fill = context.style_of(context.theme()).visuals.selection.bg_fill;
    assert!(
        output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == fill && rect.rect.contains(text))),
        "selected row has no persistent selection background"
    );
}
#[test]
fn nested_selection_marks_its_visible_containing_tile_and_path() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    app.select(3);
    for _ in 0..3 {
        frame(&mut app, &context, vec![]);
    }
    let output = frame(&mut app, &context, vec![]);
    assert_eq!(app.selected_tile(), Some(0));
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains("Selected item: image.jpg"))));
    app.navigate(2);
    app.select(3);
    app.refresh_rows();
    assert_eq!(app.map.objects[app.selected_tile().unwrap()], Some(3));
    app.back();
    app.refresh_rows();
    assert_eq!(app.navigation.directory, 1);
}
#[test]
fn all_languages_render_at_phone_and_desktop_widths_in_each_theme() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    app.settings_open = true;
    for language in 0..i18n::TAGS.len() {
        app.language = language;
        for width in [320.0, 1180.0] {
            for appearance in [Appearance::Light, Appearance::Dark] {
                context.set_theme(appearance.preference());
                let mut output = context.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 820.0),
                        )),
                        ..Default::default()
                    },
                    |ui| app.draw(ui),
                );
                assert!(!output.shapes.is_empty());
                output.textures_delta.clear();
            }
        }
    }
}
#[test]
fn long_breadcrumbs_remain_one_path_row_in_all_languages_and_themes() {
    for language in 0..i18n::TAGS.len() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for width in [320.0, 1180.0] {
                let context = egui::Context::default();
                context.set_fonts(crate::fonts::definitions());
                theme::install(&context);
                context.set_theme(appearance.preference());
                context.set_zoom_factor(1.6);
                let mut app = fixture();
                app.language = language;
                let result = Arc::make_mut(app.result.as_mut().unwrap());
                for index in 5..20 {
                    result.nodes.push(scan::Node {
                        parent: Some(if index == 5 { 2 } else { index - 1 }),
                        name: if index == 19 {
                            "current-folder".into()
                        } else {
                            format!("a-very-long-parent-directory-{index}")
                        },
                        locator: format!("/Scope/Photos/Trips/folder-{index}"),
                        native_locator: String::new(),
                        kind: Kind::Directory,
                        logical: scan::Measure::default(),
                        allocated: scan::Measure::default(),
                        complete: true,
                        hard_link: false,
                        error: None,
                        listing_complete: None,
                        path: None,
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        modified: None,
                    });
                }
                app.navigation.directory = 19;
                let mut path_rect = egui::Rect::NOTHING;
                let mut output = egui::FullOutput::default();
                for _ in 0..4 {
                    output = context.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(width / 1.6, 500.0),
                            )),
                            ..Default::default()
                        },
                        |ui| {
                            path_rect = app.path_navigation(ui).rect;
                        },
                    );
                    output.textures_delta.clear();
                }
                assert!(
                    path_rect.right() <= width / 1.6 + 1.0,
                    "path exceeds viewport: {language} {width} {path_rect:?}"
                );
                assert!(
                    path_rect.height() < if width / 1.6 < 400.0 { 130.0 } else { 90.0 },
                    "path navigation grew beyond its compact layout: {path_rect:?}"
                );
                let mut centers = Vec::new();
                let mut current_visible = false;
                let mut path_label_visible = false;
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape {
                        let label = text.galley.text();
                        let center = text.pos + text.galley.size() * 0.5;
                        if label == "›"
                            || label == "current-folder"
                            || label.starts_with("a-very-long-parent-")
                        {
                            centers.push(center.y);
                        }
                        if label == "current-folder" {
                            current_visible = shape.clip_rect.contains(center);
                        }
                        if label == i18n::text(language, "path") {
                            path_label_visible = shape.clip_rect.contains(center);
                        }
                    }
                }
                assert!(
                    current_visible && path_label_visible,
                    "current folder or path label is hidden: {language} {width}"
                );
                assert!(
                    centers.iter().all(|y| (*y - centers[0]).abs() < 3.0),
                    "breadcrumb segments wrapped: {centers:?}"
                );
            }
        }
    }
}
#[test]
fn breadcrumb_links_navigate_to_ancestors_and_back_remains_separate() {
    let context = egui::Context::default();
    context.set_fonts(crate::fonts::definitions());
    theme::install(&context);
    let mut app = fixture();
    app.navigate(2);
    for _ in 0..4 {
        frame(&mut app, &context, vec![]);
    }
    let output = frame(&mut app, &context, vec![]);
    let photos = text_position(&output, "Photos");
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text()=="Photos"
                && text.galley.job.sections.iter().any(|section| section.format.underline.width>0.0))));
    click(&mut app, &context, photos);
    assert_eq!(app.navigation.directory, 1);
    let output = frame(&mut app, &context, vec![]);
    let back = text_position(&output, "Back");
    click(&mut app, &context, back);
    assert_eq!(app.navigation.directory, 0);
}
#[test]
fn a_single_group_click_opens_all_25000_items_without_recursive_grouping() {
    let mut app = ExplorerApp::empty();
    app.language = 0;
    let nodes = (0..25001)
        .map(|i| scan::Node {
            parent: if i == 0 { None } else { Some(0) },
            name: format!("item-{i}"),
            locator: i.to_string(),
            native_locator: i.to_string(),
            kind: if i == 0 { Kind::Directory } else { Kind::File },
            logical: scan::Measure {
                known: if i == 0 {
                    25000 * 25001 / 2
                } else {
                    25001 - i as u64
                },
                ..Default::default()
            },
            allocated: scan::Measure::default(),
            complete: true,
            hard_link: false,
            error: None,
            listing_complete: None,
            path: None,
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            modified: None,
        })
        .collect();
    app.result = Some(Arc::new(ScanResult {
        schema_version: 1,
        started_unix_seconds: 0,
        elapsed_millis: 0,
        scope: String::new(),
        cancelled: false,
        limited: false,
        limit_reason: None,
        memory: None,
        cross_filesystems: false,
        errors: 0,
        scope_identity: None,
        app_version: None,
        hard_link_groups: None,
        exclusions: Vec::new(),
        nodes,
    }));
    app.navigation.selected = Some(25000);
    app.refresh_rows();
    assert!(app.map.objects.len() <= 96);
    assert!(!app.map.grouped.is_empty());
    let grouped_count = app.map.grouped.len();
    assert!(
        app.map.objects[app.selected_tile().unwrap()].is_none(),
        "a selected small file must mark the grouped tile"
    );
    assert_eq!(grouped_count, 25000);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    for label in [
        i18n::text(0, "grouped_items").to_owned(),
        format!(
            "{} ({})",
            i18n::text(0, "grouped_items"),
            i18n::integer(0, 25000)
        ),
    ] {
        for _ in 0..5 {
            frame(&mut app, &context, vec![]);
        }
        let output = frame(&mut app, &context, vec![]);
        let position = text_position(&output, &label);
        click(&mut app, &context, position);
        let output = frame(&mut app, &context, vec![]);
        assert_eq!(app.rows.len(), grouped_count);
        assert_eq!(app.map.group.as_ref().unwrap().len(), grouped_count);
        assert!(app.map.objects.is_empty());
        assert!(app.map.grouped.is_empty());
        assert_eq!(app.navigation.selected, Some(25000));
        let visible_names = output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text().starts_with("item-"))
            })
            .count();
        assert!(
            visible_names < 100,
            "group rows must remain virtualized: {visible_names}"
        );
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == i18n::text(0,"treemap"))));
        app.sort = Sort::Name;
        app.dirty = true;
        app.refresh_rows();
        let mut expected = app.map.group.clone().unwrap();
        app.result.as_ref().unwrap().sort(&mut expected, Sort::Name);
        assert_eq!(app.rows, expected);
        app.search.query = "item-25000".into();
        app.dirty = true;
        app.refresh_rows();
        assert_eq!(app.rows, vec![25000]);
        assert_eq!(app.map.group.as_ref().unwrap().len(), grouped_count);
        let output = frame(&mut app, &context, vec![]);
        let back = text_position(&output, i18n::text(0, "back"));
        click(&mut app, &context, back);
        frame(&mut app, &context, vec![]);
        assert!(app.map.group.is_none());
        assert!(app.search.query.is_empty());
        assert_eq!(app.navigation.directory, 0);
        assert_eq!(app.navigation.selected, Some(25000));
        assert_eq!(app.map.grouped.len(), grouped_count);
        assert!(app.map.objects.len() <= 96);
    }
    let _ = context.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180.0, 900.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| {
            ui.memory_mut(|memory| memory.request_focus(ui.scope_id().with(("tile", 0usize))));
            app.map(ui, 260.0, false);
        },
    );
    app.refresh_rows();
    assert_eq!(app.map.group.as_ref().unwrap().len(), 25000);
    assert_eq!(app.rows.len(), 25000);
    assert!(app.map.grouped.is_empty());
    app.phone_home = false;
    for _ in 0..4 {
        frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    }
    let output = frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    let names = output
        .shapes
        .iter()
        .filter(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().starts_with("item-")),
        )
        .count();
    assert!(
        names > 1 && names < 40,
        "the phone must virtualize the whole group, drew {names} names"
    );
    assert_eq!(app.rows.len(), 25000);
    assert_eq!(app.phone_view, PhoneView::List);
}
#[test]
fn phone_back_cancels_pending_selection_before_stale_navigation() {
    let _session = bridge::SESSION_TEST_LOCK.lock().unwrap();
    for grouped in [false, true] {
        let mut app = fixture();
        app.navigate(1);
        if grouped {
            app.map.group = Some(vec![2]);
        }
        // A second native picker clears the result before its metadata arrives.
        app.result = None;
        app.job = None;
        app.mobile_busy = true;
        app.phone_home = false;
        assert!(app.phone_back());
        assert!(!app.mobile_busy);
        assert!(app.phone_home);
        assert_eq!(app.notice, Some("cancelled"));
    }
}
#[test]
fn phone_global_results_use_root_title_size_and_proportions() {
    for search in [false, true] {
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        context.set_theme(Appearance::Light.preference());
        let mut app = fixture();
        let result = Arc::make_mut(app.result.as_mut().unwrap());
        result.nodes[0].logical.known = 1100;
        result.nodes[4].logical.known = 1000;
        app.navigate(1);
        if search {
            app.search.query = ".".into();
        } else {
            app.navigation.page = Page::Largest;
        }
        for _ in 0..4 {
            frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
        }
        let output = frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
        assert!(
            app.rows.contains(&4),
            "global results include the sibling file"
        );
        assert_eq!(app.phone_scope(), 0);
        assert!(text_position(&output, "Scope").y < 80.0);
        let fill = theme::accent(false).gamma_multiply(0.12);
        let widths: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == fill => Some(r.rect.width()),
                _ => None,
            })
            .collect();
        assert_eq!(widths.len(), 2);
        assert!(
            (widths[0] / widths[1] - 10.0).abs() < 0.01,
            "global bars must use the root total instead of saturating at the folder total"
        );
        app.search.query.clear();
        app.navigation.page = Page::Directory;
        assert_eq!(app.phone_scope(), 1, "ordinary browsing retains its folder");
    }
}
#[test]
fn readable_uri_keeps_unicode_and_never_changes_machine_locator() {
    let uri = "content://provider/document/%D0%A0%D0%BE%D0%B1%D0%B8%D0%BD%2F%E6%97%A5%E6%9C%AC";
    assert_eq!(
        readable_locator(uri),
        "content://provider/document/Робин/日本"
    );
    assert!(uri.contains("%D0"));
    for value in ["%FF", "%x0", "%", "/literal%filename"] {
        assert_eq!(readable_locator(value), value);
    }
}
#[test]
fn unicode_queries_match_names_in_every_supported_language() {
    for (name, query) in [
        ("Робин Хобб", "РОБИН"),
        ("Straße", "straße"),
        ("日本語", "日本"),
        ("Français", "FRANÇAIS"),
        ("Español", "ESPAÑOL"),
        ("Português", "PORTUGUÊS"),
        ("English", "ENGLISH"),
    ] {
        let mut app = fixture();
        Arc::make_mut(app.result.as_mut().unwrap()).nodes[4].name = name.into();
        assert_eq!(
            app.result.as_ref().unwrap().search(query, true, Sort::Size),
            vec![4]
        );
    }
}
#[test]
fn phone_screens_respect_system_bars_and_explain_unavailable_allocation() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = fixture();
    Arc::make_mut(app.result.as_mut().unwrap()).nodes[0].allocated = scan::Measure {
        unknown: 5,
        ..Default::default()
    };
    app.language = 0;
    for (home, overlay) in [
        (true, None),
        (false, None),
        (false, Some(PhoneOverlay::Details)),
        (false, Some(PhoneOverlay::Actions)),
        (false, Some(PhoneOverlay::Filter)),
    ] {
        app.phone_home = home;
        app.phone_overlay = overlay;
        for _ in 0..4 {
            let mut output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(412.0, 915.0),
                    )),
                    safe_area_insets: Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                        top: 40.0,
                        bottom: 30.0,
                        ..Default::default()
                    })),
                    ..Default::default()
                },
                |ui| app.draw(ui),
            );
            output.textures_delta.clear();
            for shape in &output.shapes {
                if let egui::Shape::Text(text) = &shape.shape
                    && shape
                        .clip_rect
                        .intersects(egui::Rect::from_min_size(text.pos, text.galley.size()))
                {
                    assert!(
                        text.pos.y >= 40.0,
                        "text under system bar: {}",
                        text.galley.text()
                    );
                }
            }
            if overlay == Some(PhoneOverlay::Filter) {
                text_position(&output, i18n::text(0, "allocated_unavailable"));
                assert!(!app.allocated);
            }
        }
    }
}

// ----- Saved results and comparison -----

fn rendered_texts(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}
/// A copy of a result after some objects changed, with aggregates recomputed.
fn variant(result: &ScanResult, edit: impl FnOnce(&mut Vec<scan::Node>)) -> ScanResult {
    let mut next = result.clone();
    for node in &mut next.nodes {
        if node.kind == Kind::Directory {
            node.logical = scan::Measure::default();
            node.allocated = scan::Measure::default();
        }
    }
    edit(&mut next.nodes);
    scan::aggregate(&mut next.nodes);
    next
}
fn app_with_saved_and_live() -> ExplorerApp {
    let mut app = fixture();
    let live = app.result.clone().unwrap();
    // Baseline: image.jpg was smaller, notes.txt did not exist, extra.bin was present.
    let saved = variant(&live, |nodes| {
        nodes[3].logical.known = 60;
        nodes[3].allocated.known = 60;
        nodes.truncate(5);
        nodes[4].logical.known = 20;
        let mut extra = nodes[4].clone();
        extra.name = "extra.bin".into();
        extra.locator = "extra.bin".into();
        extra.native_locator = "extra.bin".into();
        extra.logical.known = 400;
        extra.parent = Some(0);
        nodes.push(extra);
    });
    app.live = Some(live);
    app.saved = Some(SavedResult {
        result: Arc::new(saved),
        name: "photos-2026-09.json".into(),
    });
    app
}
fn settle(app: &mut ExplorerApp, context: &egui::Context, size: egui::Vec2) -> egui::FullOutput {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let output = frame_at(app, context, vec![], size);
        if app.changes.job.is_none() && app.open_job.is_none() {
            return frame_at(app, context, vec![], size).tap(output);
        }
        assert!(Instant::now() < deadline, "background job did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
}
trait Tap {
    fn tap(self, _: egui::FullOutput) -> Self;
}
impl Tap for egui::FullOutput {
    fn tap(self, _: egui::FullOutput) -> Self {
        self
    }
}
fn compare_in_app(app: &mut ExplorerApp, context: &egui::Context, size: egui::Vec2) {
    app.open_changes();
    app.changes.confirm_scope = true;
    app.start_compare();
    settle(app, context, size);
    assert!(
        app.changes.comparison.is_some(),
        "comparison did not finish"
    );
}

#[test]
fn saved_results_are_marked_distinctly_and_expose_no_actions_on_recorded_locations() {
    for language in 0..i18n::TAGS.len() {
        for (size, label) in [
            (egui::vec2(1180.0, 900.0), "desktop"),
            (egui::vec2(360.0, 800.0), "phone"),
        ] {
            let context = egui::Context::default();
            theme::install(&context);
            context.set_fonts(crate::fonts::definitions());
            let mut app = app_with_saved_and_live();
            app.language = language;
            app.show(View::Saved);
            for _ in 0..3 {
                frame_at(&mut app, &context, vec![], size);
            }
            let output = frame_at(&mut app, &context, vec![], size);
            let texts = rendered_texts(&output);
            let banner = i18n::text(language, "saved_banner");
            assert!(
                texts.iter().any(|t| t.starts_with(banner)),
                "banner missing: {language}, {label}"
            );
            assert!(
                app.scope.is_none() && app.provider_scope.is_none(),
                "nothing to rescan"
            );
            assert!(
                app.result
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .all(|n| n.path.is_none())
            );
            assert!(app.job.is_none(), "viewing a saved result starts no scan");
            assert!(
                texts
                    .iter()
                    .all(|t| !t.starts_with("saved_") && !t.starts_with("cmp_"))
            );
        }
    }
}

#[test]
fn comparison_renders_labelled_statuses_in_all_languages_themes_sizes_and_text_scales() {
    for language in 0..i18n::TAGS.len() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            for (size, zoom) in [
                (egui::vec2(1180.0, 900.0), 1.0),
                (egui::vec2(360.0, 800.0), 1.0),
                (egui::vec2(360.0, 800.0), 1.6),
            ] {
                let context = egui::Context::default();
                theme::install(&context);
                context.set_fonts(crate::fonts::definitions());
                context.set_theme(appearance.preference());
                context.set_zoom_factor(zoom);
                let mut app = app_with_saved_and_live();
                app.language = language;
                compare_in_app(&mut app, &context, size);
                let output = frame_at(&mut app, &context, vec![], size);
                let texts = rendered_texts(&output).join("\n");
                let t = |key| i18n::text(language, key);
                assert_eq!(
                    texts.contains(t("cmp_export_csv")),
                    cfg!(not(any(target_os = "android", target_os = "ios")))
                );
                // The grew row and the missing row carry text labels, not only colors.
                assert!(texts.contains(t("cmp_grew")), "{language} {size:?} {zoom}");
                assert!(
                    texts.contains(t("cmp_removed")),
                    "{language} {size:?} {zoom}"
                );
                assert!(texts.contains("image.jpg") && texts.contains("extra.bin"));
                assert!(
                    texts.contains(&i18n::signed_bytes(language, 40))
                        || texts.contains(&i18n::signed_bytes(language, -400)),
                );
                let screen = context.content_rect();
                for shape in &output.shapes {
                    if let egui::Shape::Text(text) = &shape.shape
                        && shape
                            .clip_rect
                            .intersects(egui::Rect::from_min_size(text.pos, text.galley.size()))
                    {
                        assert!(text.pos.x < screen.right() + 1.0, "text outside the screen");
                    }
                }
                for line in rendered_texts(&output) {
                    assert!(
                        !(line.starts_with("cmp_")
                            || line.starts_with("compare_")
                            || line.starts_with("saved_")),
                        "untranslated key shown: {line}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_comparison_screen_does_not_show_the_summary_of_a_previously_browsed_result() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(1180.0, 900.0);
    let mut app = app_with_saved_and_live();
    app.show(View::Saved);
    assert!(app.shows_saved_result());
    compare_in_app(&mut app, &context, size);
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
    assert!(
        !texts
            .iter()
            .any(|t| t == i18n::text(0, "size_caveat") || t == i18n::text(0, "scope"))
    );
    // Native actions must still treat the browsed result as a file while Changes is on top.
    assert_eq!(app.view, View::Changes);
    assert!(app.shows_saved_result());
    app.show(View::Live);
    assert!(!app.shows_saved_result());
}

#[test]
fn comparison_summary_separates_confirmed_changes_from_the_unknown_part() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = app_with_saved_and_live();
    // A file whose size is unknown now: the total must not be presented as complete.
    Arc::make_mut(app.live.as_mut().unwrap()).nodes[4].logical = scan::Measure {
        unknown: 1,
        ..Default::default()
    };
    scan::aggregate(&mut Arc::make_mut(app.live.as_mut().unwrap()).nodes);
    let size = egui::vec2(1180.0, 900.0);
    compare_in_app(&mut app, &context, size);
    let comparison = app.changes.comparison.clone().unwrap();
    let totals = comparison.totals(Dimension::Logical);
    assert!(!totals.is_complete());
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n");
    assert!(texts.contains(i18n::text(0, "cmp_tile_net_partial")));
    assert!(texts.contains(i18n::text(0, "cmp_net_partial")));
    assert!(!texts.contains(i18n::text(0, "cmp_net_complete")));
}

#[test]
fn insufficient_scope_requires_explicit_confirmation_and_swapping_reverses_the_direction() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(1180.0, 900.0);
    let mut app = app_with_saved_and_live();
    app.open_changes();
    let output = frame_at(&mut app, &context, vec![], size);
    let texts = rendered_texts(&output);
    assert!(
        texts
            .iter()
            .any(|t| t == i18n::text(0, "cmp_verdict_insufficient"))
    );
    assert!(texts.iter().any(|t| t == i18n::text(0, "compare_baseline")));
    // Without confirmation the job reports that confirmation is needed.
    app.start_compare();
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_none());
    assert!(app.changes.failure.is_some());
    app.changes.confirm_scope = true;
    app.start_compare();
    settle(&mut app, &context, size);
    let forward = app
        .changes
        .comparison
        .clone()
        .unwrap()
        .totals(Dimension::Logical)
        .net();
    app.swap_direction();
    assert!(app.changes.comparison.is_none() && !app.changes.confirm_scope);
    app.changes.confirm_scope = true;
    app.start_compare();
    settle(&mut app, &context, size);
    assert_eq!(
        app.changes
            .comparison
            .clone()
            .unwrap()
            .totals(Dimension::Logical)
            .net(),
        -forward
    );
}

#[test]
fn opening_saved_files_in_sequence_keeps_only_the_latest_and_bad_files_do_not_replace_it() {
    let files = preferences::tests::Fixture::new();
    let base = files.path().with_extension("saved");
    std::fs::create_dir_all(&base).unwrap();
    let live = fixture().result.clone().unwrap();
    let write = |name: &str, bytes: u64| {
        let result = variant(&live, |nodes| nodes[3].logical.known = bytes);
        let path = base.join(name);
        std::fs::write(&path, serde_json::to_vec(&result).unwrap()).unwrap();
        path
    };
    let (first, second) = (write("first.json", 11), write("second.json", 22));
    let bad = base.join("bad.json");
    std::fs::write(&bad, b"{\"schema_version\":2,\"nodes\":[").unwrap();
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(1180.0, 900.0);
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.open_saved(first, false);
    app.open_saved(second, false);
    settle(&mut app, &context, size);
    assert_eq!(app.saved.as_ref().unwrap().name, "second.json");
    assert_eq!(
        app.saved.as_ref().unwrap().result.nodes[3].logical.known,
        22
    );
    assert_eq!(app.view, View::Saved);
    // A damaged file reports a clear error and leaves the open result untouched.
    app.open_saved(bad, false);
    settle(&mut app, &context, size);
    assert!(app.open_error.is_some());
    assert_eq!(app.saved.as_ref().unwrap().name, "second.json");
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
    assert!(
        texts
            .iter()
            .any(|t| t == i18n::text(0, "import_error_malformed"))
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn import_budget_failure_keeps_the_current_result_and_cleans_up_the_private_copy() {
    use crate::import::{ImportError, Limits};

    let files = preferences::tests::Fixture::new();
    let path = files
        .path()
        .with_file_name("spacemosaic-import-budget.json");
    let mut app = app_with_saved_and_live();
    app.show(View::Saved);
    app.navigate(1);
    let displayed = app.result.clone().unwrap();
    let live = app.live.clone().unwrap();
    scan::write_export(&live, &path, true).unwrap();
    app.open_job = Some(crate::job::open(
        path.clone(),
        Limits {
            memory_limit: 1,
            ..Limits::platform()
        },
        true,
    ));

    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let desktop = egui::vec2(1180.0, 900.0);
    let output = settle(&mut app, &context, desktop);
    assert_eq!(app.open_error, Some(ImportError::MemoryLimit));
    assert_eq!(app.view, View::Saved);
    assert!(Arc::ptr_eq(app.result.as_ref().unwrap(), &displayed));
    assert!(Arc::ptr_eq(&app.saved.as_ref().unwrap().result, &displayed));
    assert!(Arc::ptr_eq(app.live.as_ref().unwrap(), &live));
    assert_eq!(app.navigation.directory, 1);
    assert!(!path.exists());
    let phone = frame_at(&mut app, &context, vec![], egui::vec2(360.0, 800.0));
    let detail = ImportError::MemoryLimit.detail();
    for rendered in [output, phone] {
        assert!(rendered_texts(&rendered).contains(&detail));
    }
}

#[test]
fn phone_back_leaves_comparison_then_saved_result_without_losing_either() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(360.0, 800.0);
    let mut app = app_with_saved_and_live();
    app.show(View::Saved);
    compare_in_app(&mut app, &context, size);
    app.changes.selected = Some(1);
    app.phone_overlay = Some(PhoneOverlay::ChangeDetails);
    assert!(app.phone_back(), "details sheet closes first");
    assert_eq!(app.view, View::Changes);
    assert!(app.phone_back());
    assert_eq!(app.view, View::Live);
    assert!(app.saved.is_some() && app.live.is_some());
    assert!(
        app.changes.comparison.is_some(),
        "the comparison can be reopened"
    );
}

#[test]
fn showing_an_object_from_a_change_navigates_the_matching_result() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(1180.0, 900.0);
    let mut app = app_with_saved_and_live();
    compare_in_app(&mut app, &context, size);
    let comparison = app.changes.comparison.clone().unwrap();
    let removed = (0..comparison.nodes.len())
        .find(|&i| comparison.name(i) == "extra.bin")
        .unwrap();
    let old = comparison.nodes[removed].old.unwrap();
    app.goto(crate::compare::Side::Baseline, old);
    assert_eq!(app.view, View::Saved);
    assert_eq!(app.navigation.selected, Some(old as usize));
    assert!(Arc::ptr_eq(
        app.result.as_ref().unwrap(),
        &comparison.baseline
    ));
    let grew = (0..comparison.nodes.len())
        .find(|&i| comparison.name(i) == "image.jpg")
        .unwrap();
    app.goto(
        crate::compare::Side::Current,
        comparison.nodes[grew].new.unwrap(),
    );
    assert_eq!(app.view, View::Live);
    assert_eq!(
        app.navigation.directory, 2,
        "the containing folder is opened"
    );
    assert_eq!(app.navigation.selected, Some(3));
}

#[test]
fn a_new_scan_discards_the_comparison_but_keeps_the_saved_baseline() {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = app_with_saved_and_live();
    compare_in_app(&mut app, &context, egui::vec2(1180.0, 900.0));
    let folder = preferences::tests::Fixture::new()
        .path()
        .with_extension("scan");
    std::fs::create_dir_all(&folder).unwrap();
    app.start(folder.clone());
    assert!(app.changes.comparison.is_none() && app.live.is_none());
    assert!(app.saved.is_some(), "the baseline survives a new scan");
    assert_eq!(app.view, View::Live);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_large_comparison_virtualizes_rows_and_stays_interactive() {
    // 120,000 objects per result; most are unchanged, about a sixth differ.
    let mut nodes = vec![scan::Node {
        parent: None,
        name: "data".into(),
        locator: "/data".into(),
        native_locator: "/data".into(),
        kind: Kind::Directory,
        logical: scan::Measure::default(),
        allocated: scan::Measure::default(),
        complete: true,
        hard_link: false,
        error: None,
        listing_complete: None,
        path: None,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        modified: None,
    }];
    for i in 1..120_000_usize {
        let mut node = nodes[0].clone();
        node.parent = Some(if i % 50 == 0 { 0 } else { (i / 50) * 50 }.min(i - 1));
        node.kind = if i % 50 == 0 {
            Kind::Directory
        } else {
            Kind::File
        };
        node.name = format!("n{i}");
        node.locator = format!("/data/n{i}");
        node.native_locator = node.locator.clone();
        node.logical.known = (i as u64 * 7919) % 100_000;
        nodes.push(node);
    }
    scan::aggregate(&mut nodes);
    let old = ScanResult {
        schema_version: 1,
        started_unix_seconds: 1_790_000_000,
        elapsed_millis: 1,
        scope: "/data".into(),
        cancelled: false,
        limited: false,
        limit_reason: None,
        memory: None,
        cross_filesystems: false,
        errors: 0,
        scope_identity: None,
        app_version: None,
        hard_link_groups: None,
        exclusions: Vec::new(),
        nodes: nodes.clone(),
    };
    let new = variant(&old, |nodes| {
        for (i, node) in nodes.iter_mut().enumerate() {
            if node.kind == Kind::File && i % 6 == 0 {
                node.logical.known += 1 + (i as u64 % 977);
            }
        }
    });
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.phone_home = false;
    app.live = Some(Arc::new(new));
    app.saved = Some(SavedResult {
        result: Arc::new(old),
        name: "big.json".into(),
    });
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(1180.0, 900.0);
    let started = Instant::now();
    compare_in_app(&mut app, &context, size);
    let compare_time = started.elapsed();
    let comparison = app.changes.comparison.clone().unwrap();
    assert!(comparison.totals(Dimension::Logical).grew_count > 15_000);
    let started = Instant::now();
    let output = frame_at(&mut app, &context, vec![], size);
    let frame_time = started.elapsed();
    assert!(app.changes.rows.len() > 15_000);
    assert!(
        output.shapes.len() < 2_000,
        "only the visible rows are painted: {}",
        output.shapes.len()
    );
    // Switching to the folder tree and filtering also stay bounded.
    app.changes.mode = saved::ChangeMode::Tree;
    app.changes.query = "n1".into();
    app.changes.dirty = true;
    let started = Instant::now();
    frame_at(&mut app, &context, vec![], size);
    eprintln!(
        "large comparison fixture: {} objects per result, {} diff rows, {} events; compare {:?}, first frame {:?}, tree+filter frame {:?} (debug build)",
        comparison.baseline.nodes.len(),
        comparison.nodes.len(),
        app.changes.rows.len(),
        compare_time,
        frame_time,
        started.elapsed()
    );
}
fn search_fixture(count: usize) -> ExplorerApp {
    let mut app = fixture();
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    let file = result.nodes[4].clone();
    for index in 0..count {
        let mut node = file.clone();
        node.name = format!("item-{index}.bin");
        node.locator = format!("/synthetic/{}", node.name);
        node.logical.known = (index % 37) as u64;
        node.allocated.known = (index % 19) as u64;
        result.nodes.push(node);
    }
    app
}

#[test]
fn pending_search_hides_stale_rows_instead_of_claiming_no_results() {
    for size in [egui::vec2(1180.0, 900.0), egui::vec2(430.0, 920.0)] {
        let mut app = fixture();
        app.refresh_rows();
        app.search.query = "missing".into();
        // Keep the debounce pending without depending on the test machine's speed.
        app.search.edited(Instant::now() + Duration::from_secs(60));
        app.dirty = true;
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        let output = frame_at(&mut app, &context, vec![], size);
        assert!(
            app.rows.is_empty(),
            "old directory rows must not be presented as matches"
        );
        assert!(
            !rendered_texts(&output)
                .iter()
                .any(|text| text == i18n::text(0, "no_results"))
        );
        app.search.edited(Instant::now() - search::DEBOUNCE);
        let output = frame_at(&mut app, &context, vec![], size);
        assert!(
            rendered_texts(&output)
                .iter()
                .any(|text| text == i18n::text(0, "no_results"))
        );
    }
}

#[test]
fn opening_a_background_group_does_not_expose_the_previous_directory() {
    let mut app = search_fixture(search::BACKGROUND_THRESHOLD);
    app.refresh_rows();
    assert!(!app.map.grouped.is_empty());
    app.open_group();
    app.refresh_rows();
    assert!(
        app.rows.is_empty(),
        "the previous directory is not the opened group"
    );
    assert!(app.map.objects.is_empty());
}

#[test]
fn selecting_a_background_match_updates_the_map_without_restarting_search() {
    let mut app = search_fixture(search::BACKGROUND_THRESHOLD);
    app.search.query = "notes".into();
    app.refresh_rows();
    let started = Instant::now();
    while app.rows != [4] {
        app.refresh_rows();
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    app.select(4);
    assert!(
        !app.dirty,
        "selection must not invalidate the completed search"
    );
    assert_eq!(app.map.selected, Some(0));
    app.refresh_rows();
    assert_eq!(app.rows, vec![4]);
    assert_eq!(app.map.selected, Some(0));
}

#[test]
fn hidden_phone_search_does_not_schedule_continuous_repaints() {
    for overlay in [None, Some(PhoneOverlay::Actions)] {
        let mut app = fixture();
        app.phone_home = overlay.is_none();
        app.phone_overlay = overlay;
        app.search.query = "notes".into();
        app.search.edited(Instant::now() - search::DEBOUNCE);
        let context = egui::Context::default();
        theme::install(&context);
        context.set_fonts(crate::fonts::definitions());
        for _ in 0..5 {
            frame_at(&mut app, &context, vec![], egui::vec2(430.0, 920.0));
        }
        let output = frame_at(&mut app, &context, vec![], egui::vec2(430.0, 920.0));
        assert!(output.viewport_output[&egui::ViewportId::ROOT].repaint_delay > Duration::ZERO);
        assert!(app.dirty);
    }
}

#[test]
fn background_filtering_preserves_unicode_scope_and_both_size_orders() {
    use std::sync::atomic::AtomicBool;
    let mut app = search_fixture(5000); // Exercise multiple merge runs.
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    result.nodes[5].name = "ФОТО.JPG".into();
    for query in ["", "item", "фото", "SYNTHETIC", "missing"] {
        for files_only in [false, true] {
            for sort in [Sort::Name, Sort::Size] {
                for allocated in [false, true] {
                    let request = search::Request {
                        result: app.result.as_ref().unwrap().clone(),
                        query: query.into(),
                        group: None,
                        files_only,
                        sort,
                        allocated,
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        modified_before: None,
                    };
                    let mut expected = request.result.search(query, files_only, sort);
                    if allocated && sort == Sort::Size {
                        expected.sort_unstable_by(|a, b| {
                            request.result.nodes[*b]
                                .allocated
                                .known
                                .cmp(&request.result.nodes[*a].allocated.known)
                                .then(a.cmp(b))
                        });
                    }
                    assert_eq!(request.run(&AtomicBool::new(false)).unwrap().rows, expected);
                    assert!(request.run(&AtomicBool::new(true)).is_none());
                }
            }
        }
    }
    let request = search::Request {
        result: app.result.as_ref().unwrap().clone(),
        query: "item".into(),
        group: Some(vec![5, 6, 7]),
        files_only: false,
        sort: Sort::Name,
        allocated: false,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        modified_before: None,
    };
    assert_eq!(
        request.run(&AtomicBool::new(false)).unwrap().rows,
        vec![6, 7, 5]
    );
}

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        target_pointer_width = "64"
    )
))]
#[test]
fn largest_modified_before_filters_the_whole_search_and_reset_keeps_size_order() {
    fn completed(app: &mut ExplorerApp, context: &egui::Context) -> egui::FullOutput {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let output = frame(app, context, vec![]);
            if !app.search.pending() {
                return output;
            }
            assert!(
                Instant::now() < deadline,
                "largest files search did not finish"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn names(app: &ExplorerApp) -> Vec<&str> {
        let result = app.result.as_ref().unwrap();
        app.rows
            .iter()
            .map(|&index| result.nodes[index].name.as_str())
            .collect()
    }

    let date = "2020-05-12";
    let cutoff = local_date::cutoff(date).unwrap();
    // Keep the timestamps distinct at Windows SystemTime's 100 ns precision.
    let just_before = cutoff - Duration::from_millis(1);
    let just_after = cutoff + Duration::from_millis(1);
    let extras = search::BACKGROUND_THRESHOLD;
    let mut app = fixture();
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    result.nodes[0].path = Some(PathBuf::from("Scope"));
    let template = result.nodes[4].clone();
    result.nodes.truncate(3);
    let mut push = |name: String, logical, allocated, modified| {
        let mut node = template.clone();
        node.locator = format!("Scope/{name}");
        node.name = name;
        node.logical.known = logical;
        node.allocated.known = allocated;
        node.modified = modified;
        result.nodes.push(node);
    };
    for (name, logical, allocated, modified) in [
        ("match-logical", 800, 100, Some(just_before)),
        ("match-allocated", 500, 600, Some(just_before)),
        ("match-boundary", 900, 850, Some(cutoff)),
        ("match-unknown", 900, 850, None),
        ("other-unknown", 900, 850, None),
        ("other-old", 200, 50, Some(just_before)),
    ] {
        push(name.into(), logical, allocated, modified);
    }
    for index in 0..extras {
        push(
            format!("match-fresh-{index:05}"),
            2000 + (extras - index) as u64,
            3000 + index as u64,
            Some(just_after),
        );
    }

    let context = egui::Context::default();
    context.set_fonts(crate::fonts::definitions());
    theme::install(&context);
    app.navigation.page = Page::Largest;
    let unfiltered = completed(&mut app, &context);
    assert_eq!(names(&app)[0], "match-fresh-00000");
    assert!(
        names(&app)[..extras]
            .iter()
            .all(|name| name.starts_with("match-fresh"))
    );
    assert!(
        !rendered_texts(&unfiltered)
            .iter()
            .any(|text| text == "match-logical")
    );

    let input = text_position(&unfiltered, i18n::text(0, "modified_before_format"));
    click(&mut app, &context, input);
    frame(&mut app, &context, vec![egui::Event::Text(date.into())]);
    let filtered = completed(&mut app, &context);
    assert_eq!(
        names(&app),
        ["match-logical", "match-allocated", "other-old"]
    );
    text_position(
        &filtered,
        "Files skipped due to an unknown modification date (2)",
    );
    text_position(&filtered, "match-logical");

    app.search.query = "match-".into();
    app.dirty = true;
    let searched = completed(&mut app, &context);
    assert_eq!(names(&app), ["match-logical", "match-allocated"]);
    text_position(
        &searched,
        "Files skipped due to an unknown modification date (1)",
    );

    let allocated = text_position(&searched, i18n::text(0, "allocated"));
    click(&mut app, &context, allocated);
    completed(&mut app, &context);
    assert!(app.allocated);
    assert_eq!(names(&app), ["match-allocated", "match-logical"]);

    app.map.group = Some(vec![4, 5, 7]);
    app.dirty = true;
    let grouped = completed(&mut app, &context);
    assert_eq!(names(&app), ["match-allocated"]);
    text_position(
        &grouped,
        "Files skipped due to an unknown modification date (0)",
    );
    app.back();
    app.search.query = "match-".into();
    let ungrouped = completed(&mut app, &context);
    assert_eq!(names(&app), ["match-allocated", "match-logical"]);
    let reset = text_position(&ungrouped, i18n::text(0, "reset_date"));
    click(&mut app, &context, reset);
    let reset = completed(&mut app, &context);
    assert_eq!(names(&app)[0], format!("match-fresh-{:05}", extras - 1));
    assert_eq!(app.rows.len(), extras + 4);
    assert!(app.allocated);
    assert_eq!(app.search.query, "match-");
    assert!(
        !rendered_texts(&reset)
            .iter()
            .any(|text| text.starts_with("Files skipped"))
    );
}

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        target_pointer_width = "64"
    )
))]
#[test]
fn modification_filter_survives_desktop_resize_and_can_be_reset_in_compact_layout() {
    let mut app = fixture();
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    result.nodes[0].path = Some(PathBuf::from("Scope"));
    let cutoff = local_date::cutoff("2024-12-01").unwrap();
    result.nodes[4].modified = Some(cutoff - Duration::from_secs(1));
    app.navigation.page = Page::Largest;
    app.modification_filter.before = Some(cutoff);
    app.modification_filter.input = "2024-12-01".into();
    let context = egui::Context::default();
    theme::install(&context);
    frame(&mut app, &context, vec![]);
    assert_eq!(app.rows, [4]);

    let compact = egui::vec2(360.0, 800.0);
    let output = frame_at(&mut app, &context, vec![], compact);
    assert_eq!(app.rows, [4]);
    text_position(
        &output,
        "Files skipped due to an unknown modification date (1)",
    );
    phone_click(&mut app, &context, "⇅");
    assert_eq!(app.phone_overlay, Some(PhoneOverlay::Filter));

    let minimum = egui::vec2(320.0, 400.0);
    let output = frame_at(&mut app, &context, vec![], minimum);
    for label in ["2024-12-01", i18n::text(0, "reset_date")] {
        let pos = text_position(&output, label);
        assert!(pos.x < minimum.x && pos.y < minimum.y);
    }
    phone_click(&mut app, &context, i18n::text(0, "reset_date"));
    phone_click(&mut app, &context, "←");
    let output = frame_at(&mut app, &context, vec![], compact);
    assert_eq!(app.rows, [3, 4]);
    assert!(app.modification_filter.input.is_empty());
    assert!(
        !rendered_texts(&output)
            .iter()
            .any(|text| text.starts_with("Files skipped"))
    );
    frame(&mut app, &context, vec![]);
    assert_eq!(app.rows, [3, 4]);
}

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        target_pointer_width = "64"
    )
))]
#[test]
fn modification_filter_reports_no_matching_files_in_a_partial_scan() {
    let mut app = fixture();
    let result = Arc::make_mut(app.result.as_mut().unwrap());
    result.nodes[0].path = Some(PathBuf::from("Scope"));
    result.nodes[0].complete = false;
    result.nodes[0].listing_complete = Some(false);
    result.limited = true;
    result.limit_reason = Some(scan::LimitReason::NodeLimit);
    let cutoff = local_date::cutoff("2024-12-01").unwrap();
    for index in [3, 4] {
        result.nodes[index].modified = Some(cutoff);
    }
    app.navigation.page = Page::Largest;
    app.modification_filter.before = Some(cutoff);
    app.modification_filter.input = "2024-12-01".into();
    let context = egui::Context::default();
    theme::install(&context);
    let wide = frame(&mut app, &context, vec![]);
    let compact = frame_at(&mut app, &context, vec![], egui::vec2(430.0, 920.0));
    assert!(app.rows.is_empty());
    text_position(&wide, i18n::text(0, "scan_node_limit"));
    for output in [wide, compact] {
        text_position(&output, i18n::text(0, "partial"));
        text_position(&output, i18n::text(0, "no_results"));
        assert!(
            !rendered_texts(&output)
                .iter()
                .any(|text| text == i18n::text(0, "incomplete_directory"))
        );
    }
}

#[cfg(any(
    windows,
    all(
        any(target_os = "linux", target_os = "macos"),
        target_pointer_width = "64"
    )
))]
#[test]
fn modification_date_is_unknown_in_live_details_and_absent_in_saved_results() {
    let mut app = fixture();
    Arc::make_mut(app.result.as_mut().unwrap()).nodes[0].path = Some(PathBuf::from("Scope"));
    let context = egui::Context::default();
    theme::install(&context);
    let output = file_details(&mut app, &context, 4);
    text_position(&output, "Modification date: Unknown");

    let snapshot = app.result.as_ref().unwrap().json().unwrap();
    app.view = View::Saved;
    app.set_displayed(Some(Arc::new(serde_json::from_slice(&snapshot).unwrap())));
    app.navigation.page = Page::Largest;
    let output = frame(&mut app, &context, vec![]);
    assert_eq!(app.rows, [3, 4]);
    assert!(
        !rendered_texts(&output)
            .iter()
            .any(|text| text == i18n::text(0, "modified_before"))
    );
    let output = file_details(&mut app, &context, 4);
    assert!(
        !rendered_texts(&output)
            .iter()
            .any(|text| text.starts_with("Modification date"))
    );
    app.phone_overlay = Some(PhoneOverlay::Filter);
    let output = frame_at(&mut app, &context, vec![], egui::vec2(430.0, 920.0));
    assert!(
        !rendered_texts(&output)
            .iter()
            .any(|text| text == i18n::text(0, "modified_before"))
    );
}

#[test]
fn large_search_discards_superseded_and_queued_results_and_resets_on_navigation() {
    let mut app = search_fixture(search::BACKGROUND_THRESHOLD);
    app.refresh_rows();
    let result = app.result.as_ref().unwrap().clone();
    for query in ["item", "missing", "item-49999.bin"] {
        app.search.query = query.into();
        app.dirty = true;
        app.refresh_rows();
    }
    let started = Instant::now();
    while app.rows != [50004] {
        app.refresh_rows();
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert!(Arc::ptr_eq(app.result.as_ref().unwrap(), &result));
    app.search.query = "missing".into();
    app.dirty = true;
    app.refresh_rows();
    app.navigate(1);
    app.refresh_rows();
    assert_eq!(app.rows, vec![2]);
    for _ in 0..5 {
        app.refresh_rows();
    }
    assert_eq!(app.rows, vec![2]);
    // Replacing the displayed result also discards the pending search.
    app.search.start(search::Request {
        result: result.clone(),
        query: "missing".into(),
        group: None,
        files_only: false,
        sort: Sort::Name,
        allocated: false,
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        modified_before: None,
    });
    app.set_displayed(Some(result));
    app.refresh_rows();
    assert_eq!(app.navigation.directory, 0);
    assert_eq!(app.rows.len(), search::BACKGROUND_THRESHOLD + 2);
}

#[test]
#[ignore = "explicit performance measurement on a large synthetic tree"]
fn search_responsiveness_measurement() {
    let mut app = search_fixture(600_000);
    for query in ["item-", "item-599999", "missing"] {
        let started = Instant::now();
        let rows = app
            .result
            .as_ref()
            .unwrap()
            .search(query, false, Sort::Size);
        eprintln!(
            "search: objects={}, query={query}, matches={}, elapsed_us={}, release={}",
            app.result.as_ref().unwrap().nodes.len(),
            rows.len(),
            started.elapsed().as_micros(),
            !cfg!(debug_assertions)
        );
    }
    app.refresh_rows(); // Exclude the initial directory index and font atlas.
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    frame(&mut app, &context, vec![]);
    for (query, expected) in [("item-", 600_000), ("item-599999.bin", 1), ("missing", 0)] {
        app.search.query = query.into();
        app.search.edited(Instant::now() - search::DEBOUNCE);
        app.dirty = true;
        let started = Instant::now();
        let mut maximum = Duration::ZERO;
        loop {
            let tick = Instant::now();
            frame(&mut app, &context, vec![]);
            maximum = maximum.max(tick.elapsed());
            if !app.search.pending() && !app.dirty && app.rows.len() == expected {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(1));
        }
        eprintln!(
            "background search: query={query}, matches={expected}, total_us={}, max_ui_frame_us={}",
            started.elapsed().as_micros(),
            maximum.as_micros()
        );
    }
}
#[test]
#[ignore = "explicit performance measurement on a large synthetic tree"]
fn scan_memory_responsiveness_measurement() {
    use crate::scan::memory_tests::Generated;
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.phone_home = false;
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    frame(&mut app, &context, vec![]); // Exclude initial font atlas work.
    app.job = Some(app.service.start_storage(
        Box::new(Generated::new(600_000)),
        scan::Options {
            memory_mode: crate::memory::BudgetMode::Manual { mib: 1024 },
            ..Default::default()
        },
    ));
    let mut times = Vec::new();
    let mut result_frame = Duration::ZERO;
    let started = Instant::now();
    while app.job.is_some() {
        let frame_start = Instant::now();
        frame(&mut app, &context, vec![]);
        let elapsed = frame_start.elapsed();
        if app.job.is_some() {
            times.push(elapsed);
        } else {
            result_frame = elapsed;
        }
        assert!(started.elapsed() < Duration::from_secs(60));
        if app.job.is_some() {
            std::thread::sleep(Duration::from_millis(16));
        }
    }
    let result = app.result.as_ref().unwrap();
    assert_eq!(result.nodes.len(), 600_001);
    assert!(!result.limited);
    times.sort();
    eprintln!(
        "scan responsiveness: objects={}, scan_ms={}, scanning_frames={}, frame_p95_us={}, frame_max_us={}, first_result_frame_us={}, estimated_scanner_bytes={}, budget_bytes={} (headless egui, release={})",
        result.nodes.len(),
        result.elapsed_millis,
        times.len(),
        times[times.len() * 95 / 100].as_micros(),
        times.last().unwrap().as_micros(),
        result_frame.as_micros(),
        result.memory.as_ref().unwrap().estimated_scanner_bytes,
        result.memory.as_ref().unwrap().budget_bytes,
        !cfg!(debug_assertions)
    );
    // Cancellation uses a new scan, without retaining/copying the previous tree.
    app.result = None;
    app.live = None;
    let job = app.service.start_storage(
        Box::new(Generated::new(usize::MAX)),
        scan::Options {
            memory_mode: crate::memory::BudgetMode::Manual { mib: 1024 },
            ..Default::default()
        },
    );
    while job.progress.lock().unwrap().objects < 100_000 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let cancel_start = Instant::now();
    job.cancel();
    let cancelled = loop {
        if let Some(result) = job.take() {
            break result;
        }
        assert!(cancel_start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    };
    assert!(cancelled.cancelled);
    eprintln!(
        "cancel responsiveness: objects={}, cancel_to_result_us={} (includes aggregation and 1 ms polling)",
        cancelled.nodes.len(),
        cancel_start.elapsed().as_micros()
    );
}

// ----- Comparing two opened files -----

const DAY: u64 = 86_400;
const FIRST_DAY: u64 = 1_790_000_000;

/// A schema 2 copy of a fixture result that records where it came from, as an
/// export from that platform would.
fn recorded(
    mut result: ScanResult,
    platform: &str,
    source: scan::SourceKind,
    root: &str,
    started: u64,
) -> ScanResult {
    result.schema_version = 2;
    result.started_unix_seconds = started;
    result.scope = root.into();
    result.nodes[0].locator = root.into();
    result.nodes[0].native_locator = root.into();
    for node in &mut result.nodes {
        if node.kind == Kind::Directory {
            node.listing_complete = Some(node.complete);
        }
    }
    result.scope_identity = Some(scan::ScopeIdentity {
        source,
        platform: platform.into(),
        root: root.into(),
        root_inode: None,
        root_created_unix_nanos: None,
    });
    result
}
fn macos_snapshot(result: &ScanResult, started: u64) -> ScanResult {
    recorded(
        result.clone(),
        "macos",
        scan::SourceKind::Filesystem,
        "/Users/test/Scope",
        started,
    )
}
fn android_snapshot(result: &ScanResult, started: u64) -> ScanResult {
    recorded(
        result.clone(),
        "android",
        scan::SourceKind::AndroidSaf,
        "content://com.android.externalstorage.documents/tree/primary%3ATest/document/primary%3ATest",
        started,
    )
}
/// Two files of the same area, a few days apart: image.jpg grows by 40 bytes and
/// extra.bin (400 bytes) is gone; notes.txt is unchanged.
fn two_days(make: impl Fn(&ScanResult, u64) -> ScanResult) -> (ScanResult, ScanResult) {
    let live = fixture().result.clone().unwrap();
    let before = variant(&live, |nodes| {
        nodes[3].logical.known = 60;
        nodes.truncate(5);
        nodes[4].logical.known = 20;
        let mut extra = nodes[4].clone();
        extra.name = "extra.bin".into();
        extra.locator = "extra.bin".into();
        extra.native_locator = "extra.bin".into();
        extra.logical.known = 400;
        extra.parent = Some(0);
        nodes.push(extra);
    });
    (make(&before, FIRST_DAY), make(&live, FIRST_DAY + 3 * DAY))
}
fn write_snapshot(directory: &std::path::Path, name: &str, result: &ScanResult) -> PathBuf {
    std::fs::create_dir_all(directory).unwrap();
    let path = directory.join(name);
    scan::write_export(result, &path, true).unwrap();
    path
}
/// An app that has not seen the files before, as after a restart, with both opened.
fn reopened(before: &std::path::Path, after: &std::path::Path, size: egui::Vec2) -> ExplorerApp {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.phone_home = false;
    app.open_saved_as(
        before.to_path_buf(),
        false,
        OpenTarget::Side(compare::Side::Baseline),
    );
    settle(&mut app, &context, size);
    app.open_saved_as(
        after.to_path_buf(),
        false,
        OpenTarget::Side(compare::Side::Current),
    );
    settle(&mut app, &context, size);
    app
}
fn start_and_settle(app: &mut ExplorerApp, size: egui::Vec2) {
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    app.start_compare();
    settle(app, &context, size);
}
fn net(app: &ExplorerApp) -> i128 {
    app.changes
        .comparison
        .as_ref()
        .unwrap()
        .totals(Dimension::Logical)
        .net()
}
fn files_directory(label: &str) -> (preferences::tests::Fixture, PathBuf) {
    let files = preferences::tests::Fixture::new();
    let directory = files.path().with_extension(label);
    (files, directory)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn editing_rules_after_launch_affects_only_the_next_scan() {
    let (_files, root) = files_directory("exclusions");
    std::fs::create_dir_all(root.join("cache")).unwrap();
    std::fs::write(root.join("cache/payload"), b"hidden").unwrap();
    let context = egui::Context::default();
    let mut app = ExplorerApp::empty();
    let wait_for_result = |app: &mut ExplorerApp| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.job.is_some() {
            app.poll(&context);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        app.live.clone().unwrap()
    };

    app.exclusions.rules.add("cache").unwrap();
    app.start(root);
    app.exclusions.rules.remove(0);
    let excluded = wait_for_result(&mut app);
    assert!(excluded.exclusions[0].skipped);
    assert_eq!(excluded.nodes[0].logical.known, 0);

    app.rescan();
    let full = wait_for_result(&mut app);
    assert!(full.exclusions.is_empty());
    assert_eq!(full.nodes[0].logical.known, 6);
}

#[test]
fn two_exported_scans_of_one_folder_compare_after_the_app_is_closed_and_reopened() {
    let (_files, work) = files_directory("album");
    let folder = work.join("album");
    std::fs::create_dir_all(folder.join("sub")).unwrap();
    for (name, size) in [
        ("keep.bin", 100),
        ("grow.bin", 1000),
        ("gone.bin", 5000),
        ("sub/inner.bin", 50),
    ] {
        std::fs::write(folder.join(name), vec![7; size]).unwrap();
    }
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let scan_now = |started: u64| {
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.phone_home = false;
        app.start(folder.clone());
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.live.is_none() {
            frame_at(&mut app, &context, vec![], size);
            assert!(Instant::now() < deadline, "scan did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        // The app exports through `write_export`; the date stands for another day.
        let mut result = (**app.live.as_ref().unwrap()).clone();
        result.started_unix_seconds = started;
        result
    };
    let first = write_snapshot(&work, "album-day1.json", &scan_now(FIRST_DAY));
    std::fs::write(folder.join("grow.bin"), vec![7; 3000]).unwrap();
    std::fs::remove_file(folder.join("gone.bin")).unwrap();
    std::fs::write(folder.join("new.bin"), vec![7; 700]).unwrap();
    let second = write_snapshot(&work, "album-day2.json", &scan_now(FIRST_DAY + 3 * DAY));

    // A new process: nothing from the scans is in memory except the two files.
    let mut app = reopened(&first, &second, size);
    assert!(app.live.is_none() && app.job.is_none());
    assert_eq!(app.saved.as_ref().unwrap().name, "album-day1.json");
    assert_eq!(app.second.as_ref().unwrap().name, "album-day2.json");
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Saved, View::Second)
    );
    app.open_changes();
    let setup = rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n");
    for expected in [
        "album-day1.json",
        "album-day2.json",
        &i18n::timestamp(FIRST_DAY),
        &i18n::timestamp(FIRST_DAY + 3 * DAY),
        i18n::text(0, "cmp_verdict_matching"),
        i18n::text(0, "compare_baseline"),
        i18n::text(0, "compare_current"),
    ] {
        assert!(setup.contains(expected), "setup lacks {expected}");
    }
    // The recorded identity of one real folder matches; nothing needs confirming.
    assert!(!setup.contains(i18n::text(0, "compare_confirm_scope")));
    assert!(!setup.contains(i18n::text(0, "cmp_export_csv")));
    start_and_settle(&mut app, size);
    let comparison = app.changes.comparison.clone().expect("comparison");
    let totals = comparison.totals(Dimension::Logical);
    assert_eq!(
        (totals.added, totals.removed, totals.grown, totals.shrunk),
        (700, 5000, 2000, 0)
    );
    assert_eq!(totals.net(), -2300);
    assert_eq!(
        comparison.baseline.nodes[0].logical.known as i128
            - comparison.current.nodes[0].logical.known as i128,
        2300
    );
    let output = frame_at(&mut app, &context, vec![], size);
    let texts = rendered_texts(&output).join("\n");
    for expected in [
        "gone.bin",
        "grow.bin",
        "new.bin",
        "album-day1.json",
        "album-day2.json",
    ] {
        assert!(texts.contains(expected), "result lacks {expected}");
    }
    assert!(texts.contains(&i18n::timestamp(FIRST_DAY + 3 * DAY)));
    assert_eq!(app.changes.rows.len(), 3);
    // Rows lead to the matching file.
    let row = |name: &str| {
        (0..comparison.nodes.len())
            .find(|&i| comparison.name(i) == name)
            .unwrap()
    };
    let gone = comparison.nodes[row("gone.bin")];
    app.goto(compare::Side::Baseline, gone.old.unwrap());
    assert_eq!(app.view, View::Saved);
    assert!(Arc::ptr_eq(
        app.result.as_ref().unwrap(),
        &app.saved.as_ref().unwrap().result
    ));
    assert_eq!(app.navigation.selected, Some(gone.old.unwrap() as usize));
    let fresh = comparison.nodes[row("new.bin")];
    app.goto(compare::Side::Current, fresh.new.unwrap());
    assert_eq!(app.view, View::Second);
    assert!(Arc::ptr_eq(
        app.result.as_ref().unwrap(),
        &app.second.as_ref().unwrap().result
    ));
    assert_eq!(app.navigation.selected, Some(fresh.new.unwrap() as usize));
    assert!(app.shows_saved_result());
    // Each file is still viewable on its own, with its own banner.
    app.show(View::Saved);
    let banner = rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n");
    assert!(banner.contains("album-day1.json") && banner.contains(&i18n::timestamp(FIRST_DAY)));

    // Reversing the direction reverses every status and amount.
    app.open_changes();
    app.swap_direction();
    assert!(app.changes.comparison.is_none() && !app.changes.confirm_scope);
    start_and_settle(&mut app, size);
    let back = app.changes.comparison.clone().unwrap();
    let totals = back.totals(Dimension::Logical);
    assert_eq!(
        (totals.added, totals.removed, totals.grown, totals.shrunk),
        (5000, 700, 0, 2000)
    );
    assert_eq!(net(&app), 2300);
    assert_eq!(
        back.event_status(row_of(&back, "gone.bin"), Dimension::Logical),
        Status::Added
    );
    let swapped = rendered_texts(&frame_at(&mut app, &context, vec![], size));
    let side = |key: &str, file: &str| {
        swapped.iter().any(|line| {
            line.trim_start_matches(i18n::text(0, "compare_arrow"))
                .trim_start()
                .starts_with(&format!("{}: ", i18n::text(0, key)))
                && line.contains(file)
        })
    };
    assert!(side("compare_baseline", "album-day2.json"));
    assert!(side("compare_current", "album-day1.json"));
}
fn row_of(comparison: &Comparison, name: &str) -> usize {
    (0..comparison.nodes.len())
        .find(|&i| comparison.name(i) == name)
        .unwrap()
}
use crate::compare::{self, Comparison, Status};

fn macos_pair(directory: &std::path::Path) -> (PathBuf, PathBuf) {
    let (before, after) = two_days(macos_snapshot);
    (
        write_snapshot(directory, "photos-2026-09.json", &before),
        write_snapshot(directory, "photos-2026-10.json", &after),
    )
}

#[test]
fn choosing_before_and_after_shows_files_dates_and_direction_in_every_language_and_layout() {
    let (_files, work) = files_directory("languages");
    let (before, after) = macos_pair(&work);
    for language in 0..i18n::TAGS.len() {
        // Widgets below the fold are not painted, so the phone is tall enough to hold the screen.
        for (size, zoom) in [
            (egui::vec2(1180.0, 900.0), 1.0),
            (egui::vec2(360.0, 3000.0), 1.0),
            (egui::vec2(360.0, 3000.0), 1.6),
        ] {
            let context = egui::Context::default();
            theme::install(&context);
            context.set_fonts(crate::fonts::definitions());
            context.set_zoom_factor(zoom);
            let mut app = reopened(&before, &after, size);
            app.language = language;
            app.open_changes();
            for _ in 0..2 {
                frame_at(&mut app, &context, vec![], size);
            }
            let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
            let all = texts.join("\n");
            let t = |key| i18n::text(language, key);
            for expected in [
                "photos-2026-09.json",
                "photos-2026-10.json",
                &i18n::timestamp(FIRST_DAY),
                &i18n::timestamp(FIRST_DAY + 3 * DAY),
                t("compare_baseline"),
                t("compare_current"),
                t("compare_arrow"),
                t("compare_open_before"),
                t("compare_open_after"),
                t("compare_swap"),
                t("cmp_verdict_matching"),
            ] {
                assert!(
                    all.contains(expected),
                    "{language} {size:?}: lacks {expected}"
                );
            }
            for line in &texts {
                assert!(
                    !(line.starts_with("cmp_")
                        || line.starts_with("compare_")
                        || line.starts_with("import_")),
                    "untranslated key shown: {line}"
                );
            }
            let screen = context.content_rect();
            for shape in &frame_at(&mut app, &context, vec![], size).shapes {
                if let egui::Shape::Text(text) = &shape.shape
                    && shape
                        .clip_rect
                        .intersects(egui::Rect::from_min_size(text.pos, text.galley.size()))
                {
                    assert!(text.pos.x < screen.right() + 1.0, "text outside the screen");
                }
            }
        }
    }
}

#[test]
fn the_earlier_file_defaults_to_before_and_the_choice_stays_explicit_and_reversible() {
    let (_files, work) = files_directory("order");
    let (before, after) = macos_pair(&work);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let size = egui::vec2(1180.0, 900.0);
    // Opened in the opposite order, without naming a side.
    let mut app = ExplorerApp::empty();
    app.open_saved(after.clone(), false);
    settle(&mut app, &context, size);
    app.open_saved(before.clone(), false);
    settle(&mut app, &context, size);
    assert_eq!(app.saved.as_ref().unwrap().name, "photos-2026-10.json");
    assert_eq!(app.second.as_ref().unwrap().name, "photos-2026-09.json");
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Second, View::Saved),
        "ordered by the recorded capture time"
    );
    // A choice made by hand is never reordered by later events.
    app.swap_direction();
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Saved, View::Second)
    );
    app.settle_operands();
    assert_eq!(app.changes.baseline, View::Saved);
    // Picking the result that stands on the other side reverses the direction.
    app.set_operand(compare::Side::Baseline, View::Second);
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Second, View::Saved)
    );
    // The current scan can take either side, and a missing source is ignored.
    app.set_operand(compare::Side::Current, View::Live);
    assert_eq!(app.changes.current, View::Saved);
    app.live = fixture().result.clone();
    app.set_operand(compare::Side::Current, View::Live);
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Second, View::Live)
    );
}

#[test]
fn replacing_an_operand_resets_the_diff_and_the_scope_confirmation() {
    let (_files, work) = files_directory("replace");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    app.open_changes();
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
    app.changes.selected = Some(1);
    app.changes.confirm_scope = true;
    let kept_before = app.saved.as_ref().unwrap().result.clone();
    // Another file for the After side while the comparison is on screen.
    let (_, third) = {
        let (_, later) = two_days(macos_snapshot);
        let later = variant(&later, |nodes| nodes[3].logical.known = 500);
        (
            (),
            write_snapshot(
                &work,
                "photos-2026-11.json",
                &macos_snapshot(&later, FIRST_DAY + 6 * DAY),
            ),
        )
    };
    app.open_saved_as(third, false, OpenTarget::Side(compare::Side::Current));
    assert!(app.changes.job.is_none());
    settle(&mut app, &context, size);
    assert_eq!(app.view, View::Changes, "the comparison screen stays put");
    assert_eq!(app.second.as_ref().unwrap().name, "photos-2026-11.json");
    assert!(Arc::ptr_eq(
        &app.saved.as_ref().unwrap().result,
        &kept_before
    ));
    let changes = &app.changes;
    assert!(changes.comparison.is_none() && changes.failure.is_none());
    assert!(!changes.confirm_scope && changes.selected.is_none());
    assert_eq!(
        (changes.baseline, changes.current),
        (View::Saved, View::Second)
    );
    // The screen offers a fresh start with the new file and date named.
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n");
    assert!(texts.contains("photos-2026-11.json"));
    assert!(texts.contains(&i18n::timestamp(FIRST_DAY + 6 * DAY)));
    assert!(!texts.contains("photos-2026-10.json"));
    // Choosing another source by hand resets as well.
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
    app.live = fixture().result.clone();
    app.set_operand(compare::Side::Current, View::Live);
    assert!(app.changes.comparison.is_none() && !app.changes.confirm_scope);
    // The replaced result is no longer held by the browsing state.
    app.show(View::Second);
    app.open_saved_as(
        before.clone(),
        false,
        OpenTarget::Side(compare::Side::Baseline),
    );
    settle(&mut app, &context, size);
    assert_eq!(app.saved.as_ref().unwrap().name, "photos-2026-09.json");
    assert!(
        Arc::strong_count(&kept_before) == 1,
        "the old Before was released"
    );
}

#[test]
fn a_result_for_replaced_operands_is_never_published() {
    let (_files, work) = files_directory("stale");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    let wait_for_worker = || std::thread::sleep(Duration::from_millis(400));

    // Direction changed after the worker finished, before the result was collected.
    app.start_compare();
    wait_for_worker();
    app.swap_direction();
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_none() && app.changes.job.is_none());
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Second, View::Saved)
    );

    // A file replaced after the worker finished.
    app.start_compare();
    wait_for_worker();
    app.open_saved_as(
        before.clone(),
        false,
        OpenTarget::Side(compare::Side::Current),
    );
    assert!(app.changes.job.is_none(), "a new open cancels the diff");
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_none());

    // Even a job nobody cancelled is checked against the operands now chosen.
    let stale_baseline = app.operand(View::Saved).unwrap();
    let stale_current = Arc::new((*app.operand(View::Second).unwrap()).clone());
    app.changes.job = Some(crate::job::compare(
        stale_baseline,
        stale_current,
        true,
        usize::MAX,
    ));
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_none() && app.changes.failure.is_none());

    // A diff that was cancelled by the user delivers nothing and reports nothing.
    app.start_compare();
    app.changes.job = None;
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_none() && app.changes.failure.is_none());
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
}

#[test]
fn a_newer_open_supersedes_an_older_one_and_a_cancelled_open_changes_nothing() {
    let (_files, work) = files_directory("supersede");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = ExplorerApp::empty();
    app.open_saved_as(
        before.clone(),
        false,
        OpenTarget::Side(compare::Side::Baseline),
    );
    app.open_saved_as(
        after.clone(),
        false,
        OpenTarget::Side(compare::Side::Baseline),
    );
    settle(&mut app, &context, size);
    assert_eq!(app.saved.as_ref().unwrap().name, "photos-2026-10.json");
    assert!(app.second.is_none(), "the superseded file left no trace");
    // Cancelling while reading keeps what was open.
    let shown = app.result.clone().unwrap();
    app.open_saved_as(before, false, OpenTarget::Side(compare::Side::Current));
    app.open_job = None;
    settle(&mut app, &context, size);
    assert!(app.second.is_none() && app.open_error.is_none());
    assert!(Arc::ptr_eq(app.result.as_ref().unwrap(), &shown));
}

#[test]
fn a_second_file_that_does_not_fit_beside_the_first_is_refused_and_explained() {
    let (_files, work) = files_directory("joint-open");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.phone_home = false;
    app.open_saved_as(before, false, OpenTarget::Side(compare::Side::Baseline));
    settle(&mut app, &context, size);
    let first = app.saved.as_ref().unwrap().result.clone();
    let shown = app.result.clone().unwrap();
    // What the second file needs on its own, found by bisection on the importer.
    let needed = {
        let admitted = |limit: usize| {
            crate::import::import_file(
                &after,
                crate::import::Limits {
                    memory_limit: limit,
                    ..crate::import::Limits::platform()
                },
                &std::sync::atomic::AtomicBool::new(false),
                &std::sync::atomic::AtomicU64::new(0),
            )
            .is_ok()
        };
        let (mut refused, mut accepted) = (0_usize, 64 << 20);
        assert!(admitted(accepted) && !admitted(refused));
        while refused + 1 < accepted {
            let middle = (refused + accepted) / 2;
            if admitted(middle) {
                accepted = middle;
            } else {
                refused = middle;
            }
        }
        accepted
    };
    let held = app.held_bytes();
    assert!(held >= first.retained_bytes(), "the open result is counted");
    // Enough for the file alone, not for the file next to what is held.
    app.memory_budget = Some(held + needed - 1);
    app.open_saved_as(
        after.clone(),
        false,
        OpenTarget::Side(compare::Side::Current),
    );
    settle(&mut app, &context, size);
    assert_eq!(
        app.open_error,
        Some(crate::import::ImportError::MemoryLimit)
    );
    assert!(app.second.is_none());
    assert!(Arc::ptr_eq(&app.saved.as_ref().unwrap().result, &first));
    assert!(Arc::ptr_eq(app.result.as_ref().unwrap(), &shown));
    assert_eq!(app.view, View::Saved);
    for size in [size, egui::vec2(360.0, 800.0)] {
        let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
        for key in ["import_failed", "import_error_memory", "import_kept_open"] {
            assert!(texts.iter().any(|t| t == i18n::text(0, key)), "{key}");
        }
    }
    app.open_error = None;
    // Exactly enough is accepted.
    app.memory_budget = Some(held + needed);
    app.open_saved_as(after, false, OpenTarget::Side(compare::Side::Current));
    settle(&mut app, &context, size);
    assert!(app.open_error.is_none());
    assert_eq!(app.second.as_ref().unwrap().name, "photos-2026-10.json");
    assert!(Arc::ptr_eq(&app.saved.as_ref().unwrap().result, &first));
}

#[test]
fn a_diff_that_does_not_fit_leaves_both_files_open_and_a_larger_allowance_succeeds() {
    let (_files, work) = files_directory("joint-diff");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    app.open_changes();
    let (baseline, current) = (
        app.saved.as_ref().unwrap().result.clone(),
        app.second.as_ref().unwrap().result.clone(),
    );
    let needed = {
        let flag = std::sync::atomic::AtomicBool::new(false);
        let admitted = |limit: usize| {
            compare::compare_within(baseline.clone(), current.clone(), false, &flag, limit).is_ok()
        };
        let (mut refused, mut accepted) = (0_usize, 64 << 20);
        assert!(admitted(accepted) && !admitted(refused));
        while refused + 1 < accepted {
            let middle = (refused + accepted) / 2;
            if admitted(middle) {
                accepted = middle;
            } else {
                refused = middle;
            }
        }
        accepted
    };
    let held = app.held_bytes();
    app.memory_budget = Some(held + needed - 1);
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_none() && app.changes.job.is_none());
    assert!(matches!(
        app.changes.failure,
        Some(saved::CompareFailure::Other("compare_memory_limit"))
    ));
    assert!(Arc::ptr_eq(&app.saved.as_ref().unwrap().result, &baseline));
    assert!(Arc::ptr_eq(&app.second.as_ref().unwrap().result, &current));
    for size in [size, egui::vec2(360.0, 800.0)] {
        let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
        for key in ["compare_memory_limit", "import_kept_open"] {
            assert!(
                texts.iter().any(|t| t == i18n::text(0, key)),
                "{key} at {size:?}"
            );
        }
        // Both files can still be browsed after the refusal.
    }
    app.show(View::Second);
    assert!(Arc::ptr_eq(app.result.as_ref().unwrap(), &current));
    app.open_changes();
    app.memory_budget = Some(held + needed);
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some() && app.changes.failure.is_none());
    // A finished diff counts as held, so a third file must fit beside it.
    assert!(app.held_bytes() >= held + app.changes.comparison.as_ref().unwrap().retained_bytes());
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn comparison_export_counts_its_diff_and_closed_snapshot_in_the_memory_allowance() {
    let (_files, work) = files_directory("export-held-diff");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let mut app = reopened(&before, &after, size);
    app.open_changes();
    start_and_settle(&mut app, size);

    // Keep the worker's reference alive across changes to the comparison view.
    let export = app.changes.comparison.clone().unwrap();
    let held = app.held_bytes();
    app.export_comparison = Arc::downgrade(&export);
    assert_eq!(app.held_bytes(), held, "the visible diff is counted once");

    app.swap_direction();
    assert!(app.changes.comparison.is_none());
    assert_eq!(app.held_bytes(), held, "the worker still retains the diff");

    app.close_saved(View::Saved);
    let while_exporting = app.held_bytes();
    let worker_only = export.retained_bytes() + export.baseline.retained_bytes();
    drop(export);
    assert_eq!(app.held_bytes() + worker_only, while_exporting);
}

#[test]
fn partial_older_and_incompatible_files_follow_the_scope_rules_in_both_directions() {
    let (_files, work) = files_directory("rules");
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let complete = fixture().result.clone().unwrap();

    // Partial: Photos was not listed to the end in the second file.
    let partial = variant(&complete, |nodes| {
        nodes.truncate(2);
        nodes[1].complete = false;
        nodes[1].listing_complete = Some(false);
        nodes[0].complete = false;
    });
    let mut partial = macos_snapshot(&partial, FIRST_DAY + 3 * DAY);
    // The root was listed to the end, although something below it was not.
    partial.nodes[0].listing_complete = Some(true);
    partial.nodes[1].listing_complete = Some(false);
    let full = macos_snapshot(&complete, FIRST_DAY);
    let files = (
        write_snapshot(&work, "full.json", &full),
        write_snapshot(&work, "partial.json", &partial),
    );
    let mut app = reopened(&files.0, &files.1, size);
    app.open_changes();
    start_and_settle(&mut app, size);
    let forward = app.changes.comparison.clone().unwrap();
    let totals = forward.totals(Dimension::Logical);
    // notes.txt was in a fully listed folder and is missing; Trips is only "not observed".
    assert_eq!((totals.removed, totals.removed_count), (20, 1));
    // Photos itself (listing incomplete) and Trips (not observed in it).
    assert_eq!(totals.unknown_count, 2);
    assert!(!totals.is_complete());
    let trips = row_of(&forward, "Trips");
    assert_eq!(
        forward.event_status(trips, Dimension::Logical),
        Status::Unknown
    );
    assert_eq!(
        forward.nodes[trips].reason(Dimension::Logical),
        compare::Reason::CurrentNotObserved
    );
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n");
    assert!(texts.contains(i18n::text(0, "cmp_tile_net_partial")));
    assert!(texts.contains(i18n::text(0, "cmp_limit_current_partial")));
    assert!(!texts.contains(i18n::text(0, "cmp_net_complete")));
    // Reversed: the partial file is Before. The same object is still not "new".
    app.swap_direction();
    start_and_settle(&mut app, size);
    let back = app.changes.comparison.clone().unwrap();
    let totals = back.totals(Dimension::Logical);
    assert_eq!((totals.added, totals.added_count), (20, 1));
    assert_eq!((totals.removed, totals.unknown_count), (0, 2));
    assert_eq!(
        back.nodes[row_of(&back, "Trips")].reason(Dimension::Logical),
        compare::Reason::BaselineNotObserved
    );
    assert_eq!(net(&app), 20);
    assert!(
        rendered_texts(&frame_at(&mut app, &context, vec![], size))
            .iter()
            .any(|t| t.contains(i18n::text(0, "cmp_limit_baseline_partial")))
    );

    // Older schema: no identity recorded, so a person must confirm.
    let older = {
        let (before, after) = two_days(|result, started| {
            let mut copy = result.clone();
            copy.started_unix_seconds = started;
            copy
        });
        (
            write_snapshot(&work, "old-1.json", &before),
            write_snapshot(&work, "old-2.json", &after),
        )
    };
    let mut app = reopened(&older.0, &older.1, size);
    assert_eq!(app.saved.as_ref().unwrap().result.schema_version, 1);
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
    app.open_changes();
    let texts =
        rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n") + &texts.join("");
    for key in [
        "cmp_verdict_insufficient",
        "compare_confirm_scope",
        "saved_schema_one",
    ] {
        assert!(texts.contains(i18n::text(0, key)), "{key}");
    }
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_none());
    assert!(matches!(
        app.changes.failure,
        Some(saved::CompareFailure::Other("cmp_needs_confirmation"))
    ));
    app.changes.confirm_scope = true;
    start_and_settle(&mut app, size);
    let forward = net(&app);
    let limits = app.changes.comparison.clone().unwrap().limitations.clone();
    assert!(limits.contains(&compare::Limitation::OlderSchema));
    assert!(limits.contains(&compare::Limitation::ScopeConfirmedByUser));
    app.swap_direction();
    assert!(
        !app.changes.confirm_scope,
        "the confirmation belongs to one direction"
    );
    start_and_settle(&mut app, size);
    assert!(
        app.changes.comparison.is_none(),
        "no result without a new confirmation"
    );
    app.changes.confirm_scope = true;
    start_and_settle(&mut app, size);
    assert_eq!(net(&app), -forward);

    // Incompatible areas are never compared, whatever was confirmed.
    let elsewhere = {
        let mut other = macos_snapshot(&complete, FIRST_DAY + 3 * DAY);
        other.scope = "/Users/test/Elsewhere".into();
        other.nodes[0].locator = other.scope.clone();
        other.nodes[0].native_locator = other.scope.clone();
        other.scope_identity.as_mut().unwrap().root = other.scope.clone();
        write_snapshot(&work, "elsewhere.json", &other)
    };
    let mut app = reopened(&files.0, &elsewhere, size);
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size));
    app.open_changes();
    let texts =
        rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n") + &texts.join("");
    assert!(texts.contains(i18n::text(0, "cmp_verdict_incompatible")));
    assert!(!texts.contains(i18n::text(0, "compare_confirm_scope")));
    app.changes.confirm_scope = true;
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_none());
    assert!(matches!(
        app.changes.failure,
        Some(saved::CompareFailure::Incompatible(_))
    ));
    app.swap_direction();
    start_and_settle(&mut app, size);
    assert!(matches!(
        app.changes.failure,
        Some(saved::CompareFailure::Incompatible(_))
    ));
}

#[test]
fn snapshots_recorded_on_android_compare_on_this_host_but_not_with_a_local_scan() {
    let (_files, work) = files_directory("android");
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let (day1, day2) = two_days(android_snapshot);
    let files = (
        write_snapshot(&work, "pixel-day1.json", &day1),
        write_snapshot(&work, "pixel-day2.json", &day2),
    );
    let mut app = reopened(&files.0, &files.1, size);
    app.open_changes();
    let texts = rendered_texts(&frame_at(&mut app, &context, vec![], size)).join("\n");
    assert!(texts.contains(i18n::text(0, "cmp_verdict_matching")));
    assert!(!texts.contains(i18n::text(0, "compare_confirm_scope")));
    start_and_settle(&mut app, size);
    let comparison = app
        .changes
        .comparison
        .clone()
        .expect("no confirmation needed");
    let totals = comparison.totals(Dimension::Logical);
    assert_eq!((totals.added, totals.removed, totals.grown), (0, 400, 40));
    // The host's own scan is another kind of area, even under the same root name.
    let (_, local) = two_days(macos_snapshot);
    let local = write_snapshot(&work, "mac.json", &local);
    app.open_saved_as(local, false, OpenTarget::Side(compare::Side::Current));
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_none());
    app.changes.confirm_scope = true;
    start_and_settle(&mut app, size);
    assert!(matches!(
        app.changes.failure,
        Some(saved::CompareFailure::Incompatible(_))
    ));
}

#[test]
fn a_saved_result_still_compares_with_the_current_scan_next_to_a_second_file() {
    let (_files, work) = files_directory("with-live");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = ExplorerApp::empty();
    app.language = 0;
    app.phone_home = false;
    app.live = Some(Arc::new(macos_snapshot(
        fixture().result.as_ref().unwrap(),
        FIRST_DAY + 9 * DAY,
    )));
    app.open_saved(before, false);
    settle(&mut app, &context, size);
    // One file and a scan: the original pairing, file first.
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Saved, View::Live)
    );
    app.compare_with_current(View::Saved);
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
    let kept = app.changes.comparison.clone().unwrap();
    // A second file does not disturb a pairing that is still possible.
    app.open_saved(after, false);
    settle(&mut app, &context, size);
    assert_eq!(app.second.as_ref().unwrap().name, "photos-2026-10.json");
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Saved, View::Live)
    );
    assert!(
        app.changes.comparison.is_none(),
        "a new file always resets the diff"
    );
    drop(kept);
    // A new scan forgets only comparisons that used it.
    app.set_operand(compare::Side::Current, View::Second);
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
    let folder = preferences::tests::Fixture::new()
        .path()
        .with_extension("rescan");
    std::fs::create_dir_all(&folder).unwrap();
    app.start(folder.clone());
    assert!(app.live.is_none());
    assert!(
        app.changes.comparison.is_some(),
        "a diff of two files does not depend on the scan"
    );
    app.job = None; // stand-in for a finished scan, injected below
    app.live = Some(Arc::new(macos_snapshot(
        fixture().result.as_ref().unwrap(),
        FIRST_DAY + 9 * DAY,
    )));
    app.set_operand(compare::Side::Current, View::Live);
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
    app.start(folder.clone());
    assert!(
        app.changes.comparison.is_none(),
        "this diff used the replaced scan"
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn closing_a_file_releases_it_and_removes_every_comparison_that_used_it() {
    let (_files, work) = files_directory("close");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    app.open_changes();
    start_and_settle(&mut app, size);
    app.goto(compare::Side::Current, 1);
    let weak = Arc::downgrade(&app.second.as_ref().unwrap().result);
    app.close_saved(View::Second);
    assert!(app.second.is_none() && app.changes.comparison.is_none());
    assert!(
        weak.upgrade().is_none(),
        "nothing keeps the closed file alive"
    );
    assert_eq!(app.view, View::Saved, "the other file is shown");
    // The remaining file can be paired again by opening another one.
    assert_eq!(app.changes.baseline, View::Saved);
    app.open_saved(after, false);
    settle(&mut app, &context, size);
    assert_eq!(app.second.as_ref().unwrap().name, "photos-2026-10.json");
    // Closing from the comparison screen does not leave the closed file on screen.
    app.open_changes();
    let weak = Arc::downgrade(&app.saved.as_ref().unwrap().result);
    app.show(View::Saved);
    app.open_changes();
    app.close_saved(View::Saved);
    assert!(weak.upgrade().is_none());
    assert!(
        app.result
            .as_ref()
            .is_none_or(|r| Arc::as_ptr(r) != weak.as_ptr())
    );
}

#[test]
fn the_native_comparison_page_is_driven_by_the_same_state() {
    use crate::mobile::Command;
    let (_files, work) = files_directory("native");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(360.0, 800.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    let setup = app.native_setup();
    assert_eq!(setup.before.as_ref().unwrap().name, "photos-2026-09.json");
    assert_eq!(setup.after.as_ref().unwrap().captured, FIRST_DAY + 3 * DAY);
    assert_eq!(
        setup.assessment.as_ref().unwrap().verdict,
        compare::ScopeVerdict::Matching
    );
    app.native_compare_command(Command::SwapDirection);
    assert_eq!(app.changes.baseline, View::Second);
    assert_eq!(
        app.native_setup().before.as_ref().unwrap().name,
        "photos-2026-10.json"
    );
    app.native_compare_command(Command::StartCompare);
    assert!(app.changes.job.is_some());
    settle(&mut app, &context, size);
    assert!(app.changes.comparison.is_some());
    app.native_compare_command(Command::ShowSide(compare::Side::Current));
    assert_eq!(app.view, View::Saved);
    app.native_compare_command(Command::ConfirmScope(true));
    assert!(app.changes.confirm_scope);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn native_pages_report_the_scope_of_reopened_desktop_snapshots() {
    use std::sync::{Mutex, atomic::AtomicBool};

    let (_files, work) = files_directory("native-exclusions");
    let folder = work.join("folder");
    std::fs::create_dir_all(folder.join("cache")).unwrap();
    let scan = |options| scan::scan(&folder, options, &AtomicBool::new(false), &Mutex::default());
    let before = write_snapshot(&work, "full.json", &scan(scan::Options::default()));
    let mut options = scan::Options::default();
    options.exclusions.add("cache").unwrap();
    let after = write_snapshot(&work, "filtered.json", &scan(options));
    let mut app = reopened(&before, &after, egui::vec2(1180.0, 900.0));
    app.open_changes();
    let setup = app.native_setup();

    let _session = bridge::SESSION_TEST_LOCK.lock().unwrap();
    let generation = bridge::begin();
    let result = app.second.as_ref().unwrap().result.clone();
    crate::mobile::publish_view(generation, result, true, None);
    crate::mobile::publish_setup(generation, setup);
    let page =
        |request| serde_json::from_str::<serde_json::Value>(&crate::mobile::page(request)).unwrap();
    let saved = page(r#"{"language":"en"}"#);
    assert_eq!(saved["status"], "scan_complete_in_scope");
    assert!(
        saved["summary"]
            .as_str()
            .unwrap()
            .contains("Skipped folders: 1")
    );

    let comparison = page(r#"{"language":"en","mode":"changes"}"#);
    let lines = comparison["compare"]["lines"].to_string();
    assert!(lines.contains(i18n::text(0, "cmp_different_exclusions")));
    assert!(lines.contains(i18n::text(0, "scan_complete_in_scope")));
}

#[test]
fn several_files_given_at_once_are_read_in_turn_not_one_instead_of_the_other() {
    let (_files, work) = files_directory("queue");
    let (before, after) = macos_pair(&work);
    let bad = work.join("bad.json");
    std::fs::write(&bad, b"{").unwrap();
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    // The command line lists the later export first; the earlier one is still Before.
    let mut app = ExplorerApp::empty();
    app.open_results(vec![after.clone(), before.clone()]);
    settle(&mut app, &context, size);
    assert_eq!(app.saved.as_ref().unwrap().name, "photos-2026-10.json");
    assert_eq!(app.second.as_ref().unwrap().name, "photos-2026-09.json");
    assert_eq!(app.changes.baseline, View::Second);
    // A damaged file in the list is reported and does not stop the others.
    let mut app = ExplorerApp::empty();
    app.open_results(vec![bad, before, after]);
    settle(&mut app, &context, size);
    assert!(app.open_error.is_some());
    assert!(app.saved.is_some() && app.second.is_some());
    // Cancelling the one being read cancels those waiting behind it.
    let mut app = ExplorerApp::empty();
    app.open_results(vec![
        work.join("photos-2026-09.json"),
        work.join("photos-2026-10.json"),
    ]);
    app.open_job = None;
    app.open_queue.clear();
    settle(&mut app, &context, size);
    assert!(app.saved.is_none() && app.second.is_none());
}

#[test]
fn comparing_the_shown_file_with_another_keeps_it_as_before_and_never_overwrites_it() {
    let (_files, work) = files_directory("anchor");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(1180.0, 900.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    app.open_changes();
    start_and_settle(&mut app, size);
    assert!(app.changes.comparison.is_some());
    // Both slots are full and the later file (Second) is on screen: it stays Before.
    app.show(View::Second);
    let anchor = app.second.as_ref().unwrap().result.clone();
    app.open_saved_as(
        before.clone(),
        false,
        OpenTarget::Compare(compare::Side::Current, View::Second),
    );
    // Nothing changes until the file has been read.
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Saved, View::Second)
    );
    settle(&mut app, &context, size);
    assert!(Arc::ptr_eq(&app.second.as_ref().unwrap().result, &anchor));
    assert_eq!(
        app.saved.as_ref().unwrap().result.started_unix_seconds,
        FIRST_DAY
    );
    assert_eq!(
        (app.changes.baseline, app.changes.current),
        (View::Second, View::Saved)
    );
    assert_eq!(app.view, View::Changes);
    assert!(app.changes.comparison.is_none());
}

#[test]
fn the_phone_sheet_can_close_either_file_from_any_view() {
    let (_files, work) = files_directory("sheet");
    let (before, after) = macos_pair(&work);
    let size = egui::vec2(360.0, 3000.0);
    let context = egui::Context::default();
    theme::install(&context);
    context.set_fonts(crate::fonts::definitions());
    let mut app = reopened(&before, &after, size);
    app.live = Some(Arc::new(macos_snapshot(
        fixture().result.as_ref().unwrap(),
        FIRST_DAY + 9 * DAY,
    )));
    app.show(View::Live);
    app.phone_overlay = Some(PhoneOverlay::Actions);
    let output = frame_at(&mut app, &context, vec![], size);
    for expected in [
        format!("{}: photos-2026-09.json", i18n::text(0, "saved_close")),
        format!("{}: photos-2026-10.json", i18n::text(0, "saved_close")),
        i18n::text(0, "compare_with_current").to_owned(),
    ] {
        assert!(rendered_texts(&output).contains(&expected), "{expected}");
    }
    let target = text_position(
        &output,
        &format!("{}: photos-2026-10.json", i18n::text(0, "saved_close")),
    );
    for pressed in [true, false] {
        frame_at(
            &mut app,
            &context,
            vec![
                egui::Event::PointerMoved(target),
                egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
            size,
        );
    }
    assert!(app.second.is_none() && app.saved.is_some());
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn wait_for_scan(app: &mut ExplorerApp, context: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.job.is_some() {
        assert!(Instant::now() < deadline);
        app.poll(context);
        std::thread::yield_now();
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod exact_copies {
    use super::*;
    use std::{fs, time::UNIX_EPOCH};

    fn search(app: &mut ExplorerApp, context: &egui::Context) -> Vec<String> {
        let label = i18n::text(app.language, "find_copies");
        let pos = text_position(&frame(app, context, vec![]), label);
        click(app, context, pos);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.copies.as_ref().unwrap().outcome.is_none() {
            assert!(Instant::now() < deadline);
            frame(app, context, vec![]);
        }
        rendered_texts(&frame(app, context, vec![]))
    }

    #[test]
    fn search_ignores_list_filters_groups_names_and_respects_exclusions_and_snapshots() {
        let (_files, work) = files_directory("exact-copies");
        let root = work.join("scan");
        fs::create_dir_all(root.join("elsewhere")).unwrap();
        fs::create_dir(root.join("excluded")).unwrap();
        let original = root.join("video");
        let link = root.join("alias");
        let copy = root.join("elsewhere/renamed");
        let alias = root.join("second-name");
        let other = root.join("different");
        let mut bytes = vec![2; 785_123];
        fs::write(&original, &bytes).unwrap();
        fs::hard_link(&original, &link).unwrap();
        fs::write(&copy, &bytes).unwrap();
        fs::hard_link(&copy, &alias).unwrap();
        fs::write(root.join("excluded/hidden"), &bytes).unwrap();
        *bytes.last_mut().unwrap() = 3;
        fs::write(&other, &bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&original)
            .unwrap()
            .set_modified(UNIX_EPOCH)
            .unwrap();

        let context = egui::Context::default();
        theme::install(&context);
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.exclusions.rules.add("excluded").unwrap();
        app.start(root);
        wait_for_scan(&mut app, &context);
        let snapshot = write_snapshot(&work, "scan.json", app.live.as_ref().unwrap());
        app.navigation.page = Page::Largest;
        app.search.query = "video".into();
        app.modification_filter.before = Some(UNIX_EPOCH + Duration::from_secs(86400));
        app.modification_filter.input = "1970-01-02".into();
        frame(&mut app, &context, vec![]);
        assert_eq!(app.rows.len(), 1);
        app.select(app.rows[0]);
        let labels = search(&mut app, &context);
        assert!(labels.contains(&"Independent copies: 1".into()));
        assert!(labels.contains(&"Hard links to the source: 1".into()));
        for path in [&link, &copy, &alias] {
            assert!(labels.iter().any(|text| text == path.to_str().unwrap()));
        }
        assert!(!labels.iter().any(|text| text == other.to_str().unwrap()));
        let search = app.copies.as_ref().unwrap();
        assert_eq!(
            search
                .job
                .progress
                .load(std::sync::atomic::Ordering::Relaxed),
            2 * bytes.len() as u64
        );
        app.open_result(snapshot);
        settle(&mut app, &context, egui::vec2(1180.0, 900.0));
        assert_eq!(app.view, View::Saved);
        assert!(app.copies.is_none());
        app.navigation.page = Page::Largest;
        app.select(1);
        assert!(
            !rendered_texts(&frame(&mut app, &context, vec![]))
                .contains(&"Find exact copies".into())
        );
    }

    #[test]
    fn compact_results_distinguish_a_missing_candidate_from_no_copies() {
        let (_files, root) = files_directory("missing-copy");
        fs::create_dir(&root).unwrap();
        let missing = root.join("renamed");
        fs::write(root.join("video"), b"same").unwrap();
        fs::write(&missing, b"same").unwrap();
        let context = egui::Context::default();
        context.set_fonts(crate::fonts::definitions());
        theme::install(&context);
        let size = egui::vec2(360.0, 800.0);
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.start(root);
        wait_for_scan(&mut app, &context);
        fs::remove_file(&missing).unwrap();
        app.navigation.page = Page::Largest;
        phone_click(&mut app, &context, "video");
        phone_click(&mut app, &context, "Find exact copies");
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.copies.as_ref().unwrap().outcome.is_none() {
            assert!(Instant::now() < deadline);
            frame_at(&mut app, &context, vec![], size);
        }
        let output = frame_at(&mut app, &context, vec![], size);
        let warning = text_position(&output, i18n::text(0, "copies_incomplete"));
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains(warning));
        let labels = rendered_texts(&output);
        assert!(labels.contains(&"Unchecked paths: 1".into()));
        assert!(labels.iter().any(|text| text == missing.to_str().unwrap()));
        #[cfg(target_os = "macos")]
        assert!(labels.contains(&i18n::text(0, "check_missing").to_owned()));
        assert!(
            !labels
                .iter()
                .any(|text| text == i18n::text(0, "copies_none"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_dataless_source_prompts_for_a_download() {
        use scan::live_file::{Error, Issue};
        let context = egui::Context::default();
        for (errno, key) in [
            (11, "check_not_local"),
            (13, "permission_denied"),
            (5, "check_unavailable"),
        ] {
            let error = Error::Source(Issue::Io(std::io::Error::from_raw_os_error(errno)));
            let mut output =
                context.run_ui(Default::default(), |ui| show_search_error(ui, 0, &error));
            output.textures_delta.clear();
            let labels = rendered_texts(&output);
            assert!(labels.contains(&i18n::text(0, key).to_owned()));
            assert_eq!(
                labels.contains(&i18n::text(0, "copies_source_download").to_owned()),
                errno == 11
            );
        }
    }

    #[test]
    fn a_new_scan_cancels_an_active_reader_and_cannot_display_its_reply() {
        let (_files, root) = files_directory("active-copies");
        let next = root.join("next");
        fs::create_dir_all(&next).unwrap();
        fs::write(next.join("new"), b"new").unwrap();
        fs::write(root.join("original"), vec![1; 600_000]).unwrap();
        fs::copy(root.join("original"), root.join("copy")).unwrap();
        let context = egui::Context::default();
        let mut app = ExplorerApp::empty();
        app.start(root);
        wait_for_scan(&mut app, &context);
        let scan = app.live.clone().unwrap();
        let source = scan
            .nodes
            .iter()
            .position(|n| n.name == "original")
            .unwrap();
        app.navigation.page = Page::Largest;
        app.select(source);
        let (entered, started) = mpsc::channel();
        let (resume, paused) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let timeout = Duration::from_secs(10);
        let job = crate::job::Job::spawn(
            move |cancel, progress| {
                let outcome = scan::copies::find(&scan, source, cancel, progress, || {
                    entered.send(()).unwrap();
                    paused.recv_timeout(timeout).unwrap();
                });
                done.send(matches!(outcome, Err(scan::live_file::Error::Cancelled)))
                    .unwrap();
                outcome
            },
            || unreachable!(),
        );
        app.copies = Some(copies::Search {
            source,
            job,
            outcome: None,
            pages: [0; 3],
        });
        started.recv_timeout(timeout).unwrap();
        app.start(next);
        assert!(app.copies.is_none());
        wait_for_scan(&mut app, &context);
        resume.send(()).unwrap();
        assert!(finished.recv_timeout(timeout).unwrap());
        app.navigation.page = Page::Largest;
        app.select(1);
        let labels = rendered_texts(&frame(&mut app, &context, vec![]));
        assert_eq!(app.live.as_ref().unwrap().nodes[1].name, "new");
        assert!(app.copies.is_none());
        assert!(
            !labels
                .iter()
                .any(|s| s.contains("original") || s.contains("Independent copies"))
        );
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod cache_search {
    use super::*;
    use std::fs;

    const TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

    fn results(
        app: &mut ExplorerApp,
        context: &egui::Context,
        size: egui::Vec2,
    ) -> egui::FullOutput {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.caches.as_ref().unwrap().outcome.is_none() {
            assert!(Instant::now() < deadline);
            frame_at(app, context, vec![], size);
        }
        frame_at(app, context, vec![], size)
    }

    #[test]
    fn sorted_paths_open_in_the_tree_and_snapshots_have_no_command() {
        let (_files, work) = files_directory("caches");
        let root = work.join("projects");
        let large = root.join("a/target");
        let small = root.join("b/target");
        let nested = large.join("nested");
        let plain = root.join("c/target");
        for (dir, size) in [(&large, 100), (&small, 35), (&nested, 3), (&plain, 800)] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("data"), vec![1; size]).unwrap();
            if dir != &plain {
                fs::write(dir.join("CACHEDIR.TAG"), TAG).unwrap();
            }
        }
        let context = egui::Context::default();
        theme::install(&context);
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.start(root);
        wait_for_scan(&mut app, &context);
        let snapshot = write_snapshot(&work, "scan.json", app.live.as_ref().unwrap());
        // The current filters and later payload changes must not affect scan sizes.
        app.navigation.page = Page::Largest;
        app.search.query = "unmatched".into();
        app.allocated = true;
        fs::write(large.join("data"), [1]).unwrap();
        let pos = text_position(&frame(&mut app, &context, vec![]), "Find caches");
        click(&mut app, &context, pos);
        let size = egui::vec2(1180.0, 900.0);
        let output = results(&mut app, &context, size);
        text_position(&output, "Total cache size: 267 B");
        text_position(&output, i18n::text(0, "caches_nested"));
        let [a, b, c] =
            [&large, &small, &nested].map(|p| text_position(&output, p.to_str().unwrap()));
        assert!(a.y < b.y && b.y < c.y);
        assert!(!rendered_texts(&output).contains(&plain.display().to_string()));
        click(&mut app, &context, c);
        assert!(app.caches.is_none() && app.search.query.is_empty());
        assert!(app.navigation.page == Page::Directory);
        let dir = app.navigation.directory;
        assert_eq!(
            app.result.as_ref().unwrap().nodes[dir].path.as_ref(),
            Some(&nested)
        );
        assert_eq!(app.tree.rows[0], (dir, 0));
        app.open_result(snapshot);
        let output = settle(&mut app, &context, size);
        assert_eq!(app.view, View::Saved);
        assert!(!rendered_texts(&output).contains(&"Find caches".into()));
    }

    #[test]
    fn compact_window_reports_an_unchecked_path_and_partial_total() {
        let (_files, root) = files_directory("missing-tag");
        fs::create_dir(&root).unwrap();
        let path = root.join("CACHEDIR.TAG");
        fs::write(&path, TAG).unwrap();
        let context = egui::Context::default();
        theme::install(&context);
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.start(root);
        wait_for_scan(&mut app, &context);
        fs::remove_file(&path).unwrap();
        phone_click(&mut app, &context, "More");
        phone_click(&mut app, &context, "Find caches");
        let output = results(&mut app, &context, egui::vec2(360.0, 800.0));
        text_position(&output, "Partial cache total: 0 B");
        text_position(&output, "Unchecked paths: 1");
        #[cfg(target_os = "macos")]
        text_position(&output, i18n::text(0, "check_missing"));
        text_position(&output, path.to_str().unwrap());
    }

    #[test]
    fn compact_back_closes_cache_results_before_leaving_the_scan() {
        let (_files, root) = files_directory("back-cache");
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(root.join("target/CACHEDIR.TAG"), TAG).unwrap();
        let context = egui::Context::default();
        theme::install(&context);
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.start(root);
        wait_for_scan(&mut app, &context);
        phone_click(&mut app, &context, "More");
        phone_click(&mut app, &context, "Find caches");
        let size = egui::vec2(360.0, 800.0);
        results(&mut app, &context, size);
        frame_at(
            &mut app,
            &context,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            size,
        );
        assert!(
            !app.phone_home,
            "Back left the scan behind the cache window"
        );
        assert!(app.caches.is_none());
        text_position(&frame_at(&mut app, &context, vec![], size), "target");
    }

    #[test]
    fn cancel_and_new_scan_discard_an_in_flight_tag_check() {
        let (_files, root) = files_directory("active-cache");
        let next = root.join("next");
        fs::create_dir_all(&next).unwrap();
        fs::write(root.join("CACHEDIR.TAG"), TAG).unwrap();
        let context = egui::Context::default();
        theme::install(&context);
        let mut app = ExplorerApp::empty();
        app.language = 0;
        app.start(root);
        wait_for_scan(&mut app, &context);
        for replace in [false, true] {
            let scan = app.live.clone().unwrap();
            let (entered, started) = mpsc::channel();
            let (resume, paused) = mpsc::channel();
            let (done, finished) = mpsc::channel();
            let timeout = Duration::from_secs(10);
            let job = crate::job::Job::spawn(
                move |cancel, _| {
                    let result = scan::caches::find(&scan, cancel, || {
                        entered.send(()).unwrap();
                        paused.recv_timeout(timeout).unwrap();
                    });
                    done.send(matches!(result, Err(scan::live_file::Error::Cancelled)))
                        .unwrap();
                    result
                },
                || unreachable!(),
            );
            app.caches = Some(caches::Search {
                job,
                outcome: None,
                pages: [0; 2],
            });
            started.recv_timeout(timeout).unwrap();
            if replace {
                app.start(next.clone());
                wait_for_scan(&mut app, &context);
            } else {
                frame(&mut app, &context, vec![]);
                let pos = text_position(&frame(&mut app, &context, vec![]), "Cancel");
                click(&mut app, &context, pos);
            }
            assert!(app.caches.is_none());
            resume.send(()).unwrap();
            assert!(finished.recv_timeout(timeout).unwrap());
        }
        let pos = text_position(&frame(&mut app, &context, vec![]), "Find caches");
        click(&mut app, &context, pos);
        let output = results(&mut app, &context, egui::vec2(1180.0, 900.0));
        text_position(&output, "No caches confirmed.");
        assert_eq!(
            app.live.as_ref().unwrap().nodes[0].path.as_ref(),
            Some(&next)
        );
    }
}
