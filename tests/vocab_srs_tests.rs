use chrono::{Duration, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rust_xlsxwriter::Workbook;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use vocab_srs::app::{App, Screen, StudyPhase};
use vocab_srs::audio::{sanitize_for_speech, TtsSpeaker};
use vocab_srs::error::AppError;
use vocab_srs::loader::{discover_decks, load_deck, resolve_deck_dirs};
use vocab_srs::model::{DeckProgress, VocabEntry, VoicePreference, WordProgress};
use vocab_srs::quiz::{
    build_disambiguation_hint, build_hint, contains_japanese, evaluate_typing,
    evaluate_typing_with_reading, find_meaning_siblings, mask_word_in_sentence,
};
use vocab_srs::srs::{
    apply_answer, apply_flashcard_studied, compute_deck_stats, count_practice_scopes,
    grade_word_progress, select_flashcard_batch, select_next_prompt, AnswerOutcome,
    PracticeScope, PromptReason,
};
use vocab_srs::storage::{load_progress, reset_progress, save_progress};

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("vocab_srs_test_{label}_{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn loads_sample_xlsx_decks_and_rejects_missing_columns() {
    let decks_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("decks");
    let (decks, errors) = discover_decks(&[decks_dir]).expect("discover decks");
    assert!(errors.is_empty(), "Unexpected loader errors: {errors:?}");
    assert!(decks.len() >= 2, "Expected at least 2 starter xlsx decks");

    let toeic = decks
        .iter()
        .find(|d| d.name == "toeic_b2_800_starter")
        .expect("toeic starter deck");
    assert_eq!(toeic.entries.len(), 30);
    assert_eq!(toeic.entries[0].word, "allocate");
    assert!(toeic.entries[0].example.is_some());

    let toeic_full = decks
        .iter()
        .find(|d| d.name == "toeic_study4_full")
        .expect("toeic study4 full deck");
    assert!(
        toeic_full.entries.len() >= 2000,
        "Expected 2000+ Study4 TOEIC words, got {}",
        toeic_full.entries.len()
    );

    let it_full = decks
        .iter()
        .find(|d| d.name == "it_comprehensive_full")
        .expect("it comprehensive full deck");
    assert!(
        it_full.entries.len() >= 1500,
        "Expected 1500+ IT words, got {}",
        it_full.entries.len()
    );

    let jlpt_n5 = decks
        .iter()
        .find(|d| d.name == "jlpt_n5_full")
        .expect("jlpt n5 full deck");
    assert!(
        jlpt_n5.entries.len() >= 1400,
        "Expected 1400+ JLPT N5 words, got {}",
        jlpt_n5.entries.len()
    );
    assert!(jlpt_n5.entries.iter().any(|e| contains_japanese(&e.word)));

    // Verify invalid Excel headers return explicit MissingColumns error.
    let tmp = unique_temp_dir("bad_cols");
    let bad_xlsx = tmp.join("bad.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "foo").unwrap();
    ws.write_string(0, 1, "bar").unwrap();
    ws.write_string(1, 0, "hello").unwrap();
    ws.write_string(1, 1, "xin chao").unwrap();
    wb.save(&bad_xlsx).unwrap();

    let err = load_deck(&bad_xlsx).expect_err("should fail on missing word/meaning");
    assert!(matches!(err, AppError::MissingColumns { .. }));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn srs_shortens_interval_on_repeated_misses_and_graduates_all_words() {
    let deck = vocab_srs::model::Deck {
        name: "test_deck".to_string(),
        file_path: PathBuf::from("test_deck.xlsx"),
        file_type: vocab_srs::model::DeckFileType::Xlsx,
        entries: vec![
            VocabEntry {
                id: "allocate".to_string(),
                word: "allocate".to_string(),
                pos: Some("v.".to_string()),
                ipa: Some("/ˈæləkeɪt/".to_string()),
                meaning: "phan bo".to_string(),
                example: Some("We allocate funds.".to_string()),
                example_meaning: None,
                note: None,
            },
            VocabEntry {
                id: "comply".to_string(),
                word: "comply".to_string(),
                pos: Some("v.".to_string()),
                ipa: None,
                meaning: "tuan thu".to_string(),
                example: None,
                example_meaning: None,
                note: None,
            },
        ],
    };

    let mut progress = DeckProgress::new(deck.name.clone());
    let now = Utc::now();

    // Miss "allocate" 1st time -> gap 3 turns.
    let (p1, fb1) = apply_answer(&progress, "allocate", AnswerOutcome::Incorrect, progress.total_turns, now);
    assert_eq!(fb1.next_turn_gap, Some(3));
    progress = p1;

    // Miss "allocate" 2nd time -> shorter gap 2 turns.
    let (p2, fb2) = apply_answer(&progress, "allocate", AnswerOutcome::Incorrect, progress.total_turns, now);
    assert_eq!(fb2.next_turn_gap, Some(2));
    progress = p2;

    // Miss "allocate" 3rd time -> shortest gap 1 turn.
    let (p3, fb3) = apply_answer(&progress, "allocate", AnswerOutcome::Incorrect, progress.total_turns, now);
    assert_eq!(fb3.next_turn_gap, Some(1));
    progress = p3;

    // Next unseen word is "comply". Answer correctly -> box 1, verification +6 turns.
    let prompt_comply = select_next_prompt(&deck, &progress, now, false, Some("allocate"), 1)
        .expect("should pick unseen comply");
    assert_eq!(prompt_comply.entry.id, "comply");
    assert_eq!(prompt_comply.reason, PromptReason::NewWord);

    let (p4, fb4) = apply_answer(&progress, "comply", AnswerOutcome::ExactCorrect, progress.total_turns, now);
    assert_eq!(fb4.next_turn_gap, Some(6));
    progress = p4;

    // Now "allocate" has due_at_turn <= total_turns! Should reappear immediately.
    let prompt_retry = select_next_prompt(&deck, &progress, now, false, Some("comply"), 2)
        .expect("should retry allocate");
    assert_eq!(prompt_retry.entry.id, "allocate");
    assert!(matches!(
        prompt_retry.reason,
        PromptReason::RetryAfterMiss { misses: 3 }
    ));

    // Answer both correctly through verification until deck finishes for today.
    for step in 0..10 {
        let Some(next) = select_next_prompt(&deck, &progress, now, false, None, step) else {
            break;
        };
        let base_turn = next.fast_forwarded_turn.unwrap_or(progress.total_turns);
        let (updated, _) = apply_answer(
            &progress,
            &next.entry.id,
            AnswerOutcome::ExactCorrect,
            base_turn,
            now,
        );
        progress = updated;
    }

    assert!(
        select_next_prompt(&deck, &progress, now, false, None, 99).is_none(),
        "All words should graduate once verified"
    );

    let stats = compute_deck_stats(&deck, &progress, now);
    assert_eq!(stats.mastered, 2);
    assert_eq!(stats.due_now, 0);

    // Next day (+2 days): box 2 words (1 day interval) become due again.
    let future_stats = compute_deck_stats(&deck, &progress, now + Duration::days(2));
    assert_eq!(future_stats.due_now, 2);
}

#[test]
fn quiz_masks_inflections_and_evaluates_typing() {
    let masked = mask_word_in_sentence(
        "Employees will be reimbursed for approved expenses.",
        "reimburse",
    );
    assert_eq!(masked, "Employees will be ________ for approved expenses.");

    let exact = evaluate_typing("  Reimburse ", "reimburse");
    assert!(exact.is_correct);
    assert_eq!(exact.edit_distance, 0);

    let typo = evaluate_typing("reimburs", "reimburse");
    assert!(!typo.is_correct);
    assert_eq!(typo.edit_distance, 1);

    let hint1 = build_hint("allocate", 1);
    assert!(hint1.starts_with("a "));
    assert!(hint1.contains("8 ký tự"));
}

#[test]
fn storage_saves_loads_and_resets_progress_atomically() {
    let tmp = unique_temp_dir("storage");
    let decks_dir = tmp.join("decks");
    std::fs::create_dir_all(&decks_dir).unwrap();

    let deck = vocab_srs::model::Deck {
        name: "my_toeic".to_string(),
        file_path: decks_dir.join("my_toeic.xlsx"),
        file_type: vocab_srs::model::DeckFileType::Xlsx,
        entries: vec![],
    };

    let now = Utc::now();
    let initial = load_progress(&deck).expect("load fresh progress");
    assert_eq!(initial.total_turns, 0);

    let (updated, _) = apply_answer(&initial, "allocate", AnswerOutcome::ExactCorrect, 0, now);
    save_progress(&deck, &updated).expect("save progress");

    let reloaded = load_progress(&deck).expect("reload saved progress");
    assert_eq!(reloaded.total_turns, 1);
    assert_eq!(reloaded.records["allocate"].box_level, 1);

    let reset = reset_progress(&deck).expect("reset progress");
    assert_eq!(reset.total_turns, 0);
    assert!(reset.records.is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn flashcard_first_flow_introduces_batch_before_srs_repetition() {
    let tmp = unique_temp_dir("flashcard_flow");
    let decks_dir = tmp.join("decks");
    std::fs::create_dir_all(&decks_dir).unwrap();

    let deck_path = decks_dir.join("mini_it.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "word").unwrap();
    ws.write_string(0, 1, "pos").unwrap();
    ws.write_string(0, 2, "ipa").unwrap();
    ws.write_string(0, 3, "meaning").unwrap();
    ws.write_string(0, 4, "example").unwrap();
    ws.write_string(0, 5, "note").unwrap();

    let words = [
        ("deploy", "v.", "/dɪˈplɔɪ/", "trien khai", "We deploy daily.", "[DevOps] CI/CD"),
        ("latency", "n.", "/ˈleɪtənsi/", "do tre", "Low latency matters.", "[Perf] p99"),
    ];
    for (idx, (w, p, i, m, ex, n)) in words.iter().enumerate() {
        let r = (idx + 1) as u32;
        ws.write_string(r, 0, *w).unwrap();
        ws.write_string(r, 1, *p).unwrap();
        ws.write_string(r, 2, *i).unwrap();
        ws.write_string(r, 3, *m).unwrap();
        ws.write_string(r, 4, *ex).unwrap();
        ws.write_string(r, 5, *n).unwrap();
    }
    wb.save(&deck_path).unwrap();

    let mut app = App::initialize_with(vec![decks_dir], TtsSpeaker::disabled()).expect("init app");
    assert_eq!(app.screen, Screen::DeckMenu);

    // Pressing Enter on an unseen deck starts Smart Flashcard mode first.
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Flashcard);
    assert_eq!(app.flashcard.as_ref().unwrap().current_entry().unwrap().word, "deploy");
    assert!(!app.flashcard.as_ref().unwrap().flipped);

    // Space flips the card, [1] repeats it at the end of the flashcard queue.
    app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    assert!(app.flashcard.as_ref().unwrap().flipped);
    app.handle_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Flashcard);
    assert_eq!(app.flashcard.as_ref().unwrap().current_entry().unwrap().word, "latency");

    // Flip and grade "latency" with [2], then flip and grade repeated "deploy" with [Enter].
    app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Flashcard);
    assert_eq!(app.flashcard.as_ref().unwrap().current_entry().unwrap().word, "deploy");

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.flashcard.as_ref().unwrap().flipped);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    // After finishing the flashcard batch, the app transitions to Repetition typing.
    assert_eq!(app.screen, Screen::Study);
    assert_eq!(app.study_phase, StudyPhase::Answering);
    assert!(app.active_card.is_some());

    // Direct helper check on select_flashcard_batch & apply_flashcard_studied.
    let deck = load_deck(&deck_path).unwrap();
    let fresh = DeckProgress::new(deck.name.clone());
    let batch = select_flashcard_batch(&deck, &fresh, 1, 7);
    assert_eq!(batch.len(), 1);
    let after_fc = apply_flashcard_studied(&fresh, &batch[0].id, 2, 1);
    assert!(after_fc.records[&batch[0].id].is_introduced());
    assert_eq!(compute_deck_stats(&deck, &after_fc, Utc::now()).unseen, 1);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn flashcard_batch_transitions_to_typing_even_when_unseen_words_remain() {
    let tmp = unique_temp_dir("flashcard_large_deck");
    let decks_dir = tmp.join("decks");
    std::fs::create_dir_all(&decks_dir).unwrap();

    let deck_path = decks_dir.join("large_toeic.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "word").unwrap();
    ws.write_string(0, 1, "meaning").unwrap();

    let words = [
        ("goods", "hang hoa"),
        ("elevator", "thang may"),
        ("bicycle", "xe dap"),
        ("fax", "may fax"),
        ("conference", "hoi nghi"),
        ("invoice", "hoa don"),
        ("receipt", "bien lai"),
        ("budget", "ngan sach"),
    ];
    for (idx, (w, m)) in words.iter().enumerate() {
        let r = (idx + 1) as u32;
        ws.write_string(r, 0, *w).unwrap();
        ws.write_string(r, 1, *m).unwrap();
    }
    wb.save(&deck_path).unwrap();

    let mut app = App::initialize_with(vec![decks_dir], TtsSpeaker::disabled()).expect("init app");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Flashcard);

    // Grade first 5 cards with a mix of [2] and [3]; unseen words (invoice, receipt, budget) remain.
    for idx in 0..5 {
        app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        let grade = if idx % 2 == 0 { '2' } else { '3' };
        app.handle_key(KeyEvent::new(KeyCode::Char(grade), KeyModifiers::NONE));
    }

    // Must enter typing repetition for all 5 introduced words before starting the next flashcard batch.
    assert_eq!(app.screen, Screen::Study);
    let mut practiced = std::collections::HashSet::new();
    for _ in 0..5 {
        assert_eq!(app.screen, Screen::Study);
        let word = app.active_card.as_ref().expect("active study card").entry.word.clone();
        practiced.insert(word.clone());
        for ch in word.chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(app.study_phase, StudyPhase::FeedbackCorrect { .. }));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    }
    let expected_first_batch: std::collections::HashSet<String> =
        ["goods", "elevator", "bicycle", "fax", "conference"]
            .into_iter()
            .map(str::to_string)
            .collect();
    assert_eq!(practiced, expected_first_batch);

    // "goods" reaches its 6-turn verification at turn 8; once verified, the next flashcard batch opens.
    assert_eq!(app.screen, Screen::Study);
    let verify_card = app.active_card.as_ref().expect("verification card");
    assert_eq!(verify_card.entry.word, "goods");
    assert_eq!(verify_card.reason, PromptReason::SessionVerification);
    for ch in "goods".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
    assert_eq!(
        app.status_message.as_deref(),
        Some("🔊 Đang đọc: goods")
    );
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Flashcard);

    // Ctrl+P / Ctrl+E and uppercase P / E shortcuts stay safe in Study phases without leaking characters.
    app.handle_key(KeyEvent::new(KeyCode::Char('P'), KeyModifiers::NONE));
    for _ in 0..3 {
        app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    }
    assert_eq!(app.screen, Screen::Study);
    let answering_word = app.active_card.as_ref().unwrap().entry.word.clone();
    app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
    assert_eq!(app.active_card.as_ref().unwrap().input, "");
    assert_eq!(
        app.status_message.as_deref(),
        Some("🔊 Đang phát âm gợi ý...")
    );
    assert!(!app.status_message.as_deref().unwrap().contains(&answering_word));
    app.handle_key(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
    assert!(matches!(app.study_phase, StudyPhase::FeedbackIncorrect { .. }));
    app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
    app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
    if let StudyPhase::FeedbackIncorrect { retype_input, .. } = &app.study_phase {
        assert_eq!(retype_input, "");
    } else {
        panic!("Expected FeedbackIncorrect phase");
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn legacy_progress_json_deserializes_and_audio_sanitizes() {
    let legacy_json = r#"{
        "deck_name": "it_common_starter",
        "total_turns": 3,
        "daily_reviewed": 3,
        "last_study_date": "2026-12-20",
        "new_word_order": "Sequential",
        "records": {
            "deploy": {
                "word_id": "deploy",
                "box_level": 0,
                "lapse_count": 1,
                "session_misses": 1,
                "correct_count": 0,
                "ease_factor": 2.3,
                "interval_days": 0,
                "next_review_at": null,
                "last_reviewed_at": "2026-12-20T07:17:34Z",
                "due_at_turn": 4,
                "session_verified": false
            }
        }
    }"#;

    let parsed: DeckProgress = serde_json::from_str(legacy_json).expect("legacy progress should parse");
    assert!(parsed.auto_pronounce);
    assert_eq!(parsed.voice_preference, VoicePreference::Female);
    assert_eq!(parsed.flashcard_batch_size, 5);
    assert!(parsed.records["deploy"].is_introduced());

    assert_eq!(sanitize_for_speech("require / request"), "require, request");

    let mut speaker = TtsSpeaker::new_lazy();
    speaker.speak("allocate", VoicePreference::Female).expect("speak word");
    speaker.speak("食[た]べる", VoicePreference::Female).expect("speak japanese word");
    speaker.stop().expect("stop speech");
}

#[test]
fn japanese_n5_supports_kanji_kana_romaji_typing_and_furigana_cloze() {
    assert_eq!(
        sanitize_for_speech("毎日[まいにち] 食[た]べます。"),
        "毎日 食べます。"
    );

    let masked = mask_word_in_sentence("毎日[まいにち] 野菜[やさい]を 食[た]べます。", "食べる");
    assert_eq!(masked, "毎日 野菜を ________ます。");

    assert!(evaluate_typing_with_reading("食べる", "食べる", Some("たべる (taberu)")).is_correct);
    assert!(evaluate_typing_with_reading("たべる", "食べる", Some("たべる (taberu)")).is_correct);
    assert!(evaluate_typing_with_reading("taberu", "食べる", Some("たべる (taberu)")).is_correct);

    assert!(evaluate_typing_with_reading("コーヒー", "コーヒー", Some("コーヒー (koohii)")).is_correct);
    assert!(evaluate_typing_with_reading("こーひー", "コーヒー", Some("コーヒー (koohii)")).is_correct);
    assert!(evaluate_typing_with_reading("koohii", "コーヒー", Some("コーヒー (koohii)")).is_correct);
}

#[test]
fn study_screen_hides_note_spoiler_while_answering_and_reveals_after() {
    let tmp = unique_temp_dir("note_spoiler");
    let decks_dir = tmp.join("decks");
    std::fs::create_dir_all(&decks_dir).unwrap();

    let deck_path = decks_dir.join("spoiler_check.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "word").unwrap();
    ws.write_string(0, 1, "meaning").unwrap();
    ws.write_string(0, 2, "example").unwrap();
    ws.write_string(0, 3, "note").unwrap();
    ws.write_string(1, 0, "noon").unwrap();
    ws.write_string(1, 1, "giua trua").unwrap();
    ws.write_string(1, 2, "We should be there by noon.").unwrap();
    ws.write_string(1, 3, "[Study4 List 1 · daily · beginner] Noon = 12 gio trua").unwrap();
    wb.save(&deck_path).unwrap();

    let mut app = App::initialize_with(vec![decks_dir], TtsSpeaker::disabled()).expect("init app");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Study);
    assert_eq!(app.study_phase, StudyPhase::Answering);

    let render_text = |app: &App| -> String {
        let backend = ratatui::backend::TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| vocab_srs::ui::render(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        buf.content()
            .iter()
            .map(|c| c.symbol())
            .collect::<Vec<_>>()
            .join("")
    };

    let answering_view = render_text(&app);
    assert!(answering_view.contains("[Study4 List 1"));
    assert!(
        !answering_view.contains("Noon = 12 gio trua"),
        "Memory tip spoiler must stay hidden while answering"
    );

    for ch in "noon".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(app.study_phase, StudyPhase::FeedbackCorrect { .. }));

    let revealed_view = render_text(&app);
    assert!(revealed_view.contains("Noon = 12 gio trua"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn detects_real_toeic_synonyms_and_masks_secondary_slash_variants() {
    let deck_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("decks")
        .join("toeic_study4_full.xlsx");
    let deck = load_deck(&deck_path).expect("load toeic_study4_full.xlsx");

    let copier = deck.entries.iter().find(|e| e.word == "copier").expect("copier");
    let copier_sibs = find_meaning_siblings(&deck, copier);
    assert!(
        copier_sibs
            .iter()
            .any(|s| s.word == "photocopier" && s.pos_compatible),
        "copier and photocopier must detect each other even when photocopier lacks POS"
    );

    let receipt = deck.entries.iter().find(|e| e.word == "receipt").expect("receipt");
    let receipt_sibs = find_meaning_siblings(&deck, receipt);
    assert!(
        receipt_sibs
            .iter()
            .any(|s| s.word == "invoice" && s.pos_compatible),
        "receipt and invoice must detect overlapping 'hóa đơn' meaning"
    );

    let supply_provide = deck
        .entries
        .iter()
        .find(|e| e.word == "supply / provide")
        .expect("supply / provide");
    let ex = supply_provide.example.as_deref().expect("example");
    let masked = mask_word_in_sentence(ex, &supply_provide.word);
    assert!(
        !masked.to_lowercase().contains("provide"),
        "secondary slash variant should be masked in example: {masked}"
    );
    assert!(masked.contains("________"));

    assert_eq!(
        build_disambiguation_hint("website", "webpage"),
        "w e b s _ _ _ (7 ký tự)"
    );
    assert_eq!(
        build_hint("require / request", 1),
        "r _ _ _ _ _ _ (7 ký tự)"
    );
}

#[test]
fn synonym_collision_during_typing_gives_free_disambiguation_without_lapse() {
    let tmp = unique_temp_dir("synonym_disambiguation");
    let decks_dir = tmp.join("decks");
    std::fs::create_dir_all(&decks_dir).unwrap();

    let deck_path = decks_dir.join("synonyms.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "word").unwrap();
    ws.write_string(0, 1, "pos").unwrap();
    ws.write_string(0, 2, "meaning").unwrap();
    ws.write_string(0, 3, "example").unwrap();

    let rows = [
        ("copier", "n.", "máy photocopy", "The copier is in the office."),
        ("photocopier", "", "máy photocopy", "The hotel has a photocopier for guests."),
        ("invoice", "n.", "hóa đơn", "They sent an invoice for $250."),
        ("receipt", "n.", "biên lai, hóa đơn", "Make sure you get a receipt."),
        ("website", "n.", "trang web", "Visit our website for details."),
        ("webpage", "n.", "trang web", "Bookmark this webpage for later."),
    ];
    for (idx, (w, p, m, ex)) in rows.iter().enumerate() {
        let r = (idx + 1) as u32;
        ws.write_string(r, 0, *w).unwrap();
        ws.write_string(r, 1, *p).unwrap();
        ws.write_string(r, 2, *m).unwrap();
        ws.write_string(r, 3, *ex).unwrap();
    }
    wb.save(&deck_path).unwrap();

    let mut app = App::initialize_with(vec![decks_dir], TtsSpeaker::disabled()).expect("init app");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Flashcard);

    let render_text = |app: &App| -> String {
        let backend = ratatui::backend::TestBackend::new(110, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| vocab_srs::ui::render(f, app)).unwrap();
        let buf = terminal.backend().buffer();
        buf.content()
            .iter()
            .map(|c| c.symbol())
            .collect::<Vec<_>>()
            .join("")
    };

    // Flip first flashcard ("copier") and verify sibling appears on the back.
    app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
    let fc_back = render_text(&app);
    assert!(fc_back.contains("photocopier"));

    // Grade first 5 cards in batch to enter Study mode on "copier".
    app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    for _ in 0..4 {
        app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    }
    assert_eq!(app.screen, Screen::Study);
    assert_eq!(app.active_card.as_ref().unwrap().entry.word, "copier");

    // Answering screen displays length cue without spoiling "copier" or "photocopier".
    let study_view = render_text(&app);
    assert!(study_view.contains("Phân biệt: 6 ký tự"));
    assert!(!study_view.contains("photocopier"));

    // Typing "photocopier" instead of "copier" does NOT cause a lapse or incorrect feedback.
    for ch in "photocopier".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.study_phase, StudyPhase::Answering);
    assert_eq!(app.session_answered, 0);
    assert_eq!(app.active_card.as_ref().unwrap().input, "");
    let nudge_view = render_text(&app);
    assert!(nudge_view.contains("ĐÚNG NGHĨA"));
    assert!(nudge_view.contains("c _ _ _ _ _ (6 ký tự)"));

    // Now typing "copier" passes cleanly with ExactCorrect (box_level 1, 0 lapses).
    for ch in "copier".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(app.study_phase, StudyPhase::FeedbackCorrect { .. }));
    let progress = &app.decks[0].progress.records["copier"];
    assert_eq!(progress.lapse_count, 0);
    assert_eq!(progress.box_level, 1);

    // Move to "photocopier" and verify genuinely wrong word still counts as Incorrect.
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.active_card.as_ref().unwrap().entry.word, "photocopier");
    for ch in "banana".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(app.study_phase, StudyPhase::FeedbackIncorrect { .. }));
    assert_eq!(app.decks[0].progress.records["photocopier"].lapse_count, 1);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn resolve_deck_dirs_finds_workspace_decks_when_launched_from_target_release() {
    let tmp = unique_temp_dir("target_launch");
    let workspace_decks = tmp.join("decks");
    let target_release = tmp.join("target").join("release");
    std::fs::create_dir_all(&workspace_decks).unwrap();
    std::fs::create_dir_all(&target_release).unwrap();
    std::fs::write(tmp.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();

    let exe_path = target_release.join("vocab-srs.exe");
    let resolved = resolve_deck_dirs(Some(&target_release), Some(&exe_path));
    assert_eq!(resolved, vec![workspace_decks.clone()]);

    let app = App::initialize_with(resolved, TtsSpeaker::disabled()).expect("init app");
    assert!(!target_release.join("decks").exists());
    assert_eq!(app.deck_dirs, vec![workspace_decks]);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn soft_downgrade_drops_one_level_and_locks_after_recovery_verification() {
    let now = Utc::now();
    let mut wp = WordProgress::new("allocate".to_string());
    wp.box_level = 4;
    wp.interval_days = 7;
    wp.flashcard_seen = true;
    wp.session_verified = true;

    // Miss at level 4 -> drops exactly 1 level to 3 and requires intra-session retry.
    let (after_miss, miss_fb) = grade_word_progress(&wp, AnswerOutcome::Incorrect, 10, now);
    assert_eq!(after_miss.box_level, 3);
    assert!(after_miss.recovery_pending);
    assert_eq!(after_miss.due_at_turn, Some(13));
    assert_eq!(miss_fb.new_box_level, 3);

    // Passing the retry locks in at level 3 (3 days), not jumping back to 4.
    let (after_recover, recover_fb) =
        grade_word_progress(&after_miss, AnswerOutcome::ExactCorrect, 13, now);
    assert_eq!(after_recover.box_level, 3);
    assert!(!after_recover.recovery_pending);
    assert_eq!(after_recover.due_at_turn, None);
    assert_eq!(after_recover.interval_days, 3);
    assert_eq!(recover_fb.next_interval_days, Some(3));

    // Hint (AssistedCorrect) at level 3 -> drops 1 level to 2, then locks at level 2 (1 day).
    let (after_hint, _) =
        grade_word_progress(&after_recover, AnswerOutcome::AssistedCorrect, 20, now);
    assert_eq!(after_hint.box_level, 2);
    assert!(after_hint.recovery_pending);
    assert_eq!(after_hint.due_at_turn, Some(24));

    let (after_hint_recover, _) =
        grade_word_progress(&after_hint, AnswerOutcome::ExactCorrect, 24, now);
    assert_eq!(after_hint_recover.box_level, 2);
    assert!(!after_hint_recover.recovery_pending);
    assert_eq!(after_hint_recover.interval_days, 1);

    // Miss at level 2 -> drops to level 1, then passes retry back to level 2 (1 day).
    let (after_lvl2_miss, _) =
        grade_word_progress(&after_hint_recover, AnswerOutcome::Incorrect, 30, now);
    assert_eq!(after_lvl2_miss.box_level, 1);
    assert!(after_lvl2_miss.recovery_pending);
    let (after_lvl2_recover, _) =
        grade_word_progress(&after_lvl2_miss, AnswerOutcome::ExactCorrect, 33, now);
    assert_eq!(after_lvl2_recover.box_level, 2);
    assert!(!after_lvl2_recover.recovery_pending);
    assert_eq!(after_lvl2_recover.interval_days, 1);
}

#[test]
fn level_targeted_practice_allows_drilling_specific_box_regardless_of_srs_schedule() {
    let tmp = unique_temp_dir("level_practice");
    let decks_dir = tmp.join("decks");
    std::fs::create_dir_all(&decks_dir).unwrap();

    let deck_path = decks_dir.join("level_drill.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "word").unwrap();
    ws.write_string(0, 1, "meaning").unwrap();
    let rows = [
        ("alpha", "chu alpha"),
        ("beta", "chu beta"),
        ("gamma", "chu gamma"),
    ];
    for (idx, (w, m)) in rows.iter().enumerate() {
        let r = (idx + 1) as u32;
        ws.write_string(r, 0, *w).unwrap();
        ws.write_string(r, 1, *m).unwrap();
    }
    wb.save(&deck_path).unwrap();

    // Pre-seed progress: alpha at level 2 (not due yet), beta at level 3 (not due yet), gamma unseen.
    let deck = load_deck(&deck_path).unwrap();
    let future = Utc::now() + Duration::days(5);
    let mut progress = DeckProgress::new(deck.name.clone());
    let mut wp_alpha = WordProgress::new("alpha".to_string());
    wp_alpha.box_level = 2;
    wp_alpha.flashcard_seen = true;
    wp_alpha.session_verified = true;
    wp_alpha.interval_days = 1;
    wp_alpha.next_review_at = Some(future);
    let mut wp_beta = WordProgress::new("beta".to_string());
    wp_beta.box_level = 3;
    wp_beta.flashcard_seen = true;
    wp_beta.session_verified = true;
    wp_beta.interval_days = 3;
    wp_beta.next_review_at = Some(future);
    progress.records.insert("alpha".to_string(), wp_alpha);
    progress.records.insert("beta".to_string(), wp_beta);
    save_progress(&deck, &progress).unwrap();

    let counts = count_practice_scopes(&deck, &progress);
    assert_eq!(counts.all_in_deck, 3);
    assert_eq!(counts.all_learned, 2);
    assert_eq!(counts.by_level[2], 1);
    assert_eq!(counts.by_level[3], 1);
    assert_eq!(counts.unseen, 1);

    let mut app = App::initialize_with(vec![decks_dir], TtsSpeaker::disabled()).expect("init app");
    // Open PracticeSetup from DeckMenu with [c] even though gamma is unseen and nothing is due.
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::PracticeSetup);

    // Select [4] = Level(2) in free mode (default), then Enter.
    app.handle_key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::Study);
    assert_eq!(
        app.practice_session.as_ref().unwrap().scope,
        PracticeScope::Level(2)
    );
    assert_eq!(app.active_card.as_ref().unwrap().entry.word, "alpha");

    // Miss once in free practice: stays box_level 2 and stays in queue for retry.
    for ch in "wrong".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(app.study_phase, StudyPhase::FeedbackIncorrect { .. }));
    assert_eq!(app.decks[0].progress.records["alpha"].box_level, 2);
    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));

    // Retry "alpha" correctly -> finishes the Level 2 round.
    assert_eq!(app.active_card.as_ref().unwrap().entry.word, "alpha");
    for ch in "alpha".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(matches!(app.study_phase, StudyPhase::FeedbackCorrect { .. }));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::SessionComplete);

    // From SessionComplete, press [c], pick [5] = Level(3), toggle [m] to update SRS, and pass "beta".
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert_eq!(app.screen, Screen::PracticeSetup);
    app.handle_key(KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert!(app.practice_update_srs);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.active_card.as_ref().unwrap().entry.word, "beta");

    for ch in "beta".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
    }
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.decks[0].progress.records["beta"].box_level, 4);

    let _ = std::fs::remove_dir_all(&tmp);
}
