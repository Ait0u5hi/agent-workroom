use super::*;

fn at(text: &str) -> i64 {
    text.parse::<ZonedDateTime>()
        .unwrap_or_else(|e| panic!("{text}: {e}"))
        .timestamp()
        .as_second()
}

fn tz(name: &str) -> TimeZone {
    zone(Some(name)).unwrap()
}

fn text(scope: &str, measure: &str, limit: &str, period: &str) -> BudgetText {
    BudgetText {
        scope: scope.into(),
        measure: measure.into(),
        limit: limit.into(),
        period: period.into(),
        ..BudgetText::default()
    }
}

#[test]
fn a_day_a_week_and_a_month_start_where_the_calendar_of_the_time_zone_says() {
    let berlin = tz("Europe/Berlin");
    let now = at("2026-12-15T10:30:00+01:00[Europe/Berlin]");
    assert_eq!(
        bounds(Period::Day, &berlin, now).unwrap(),
        (
            at("2026-12-15T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2026-12-16T00:00:00+01:00[Europe/Berlin]"))
        )
    );
    // 15 December 2026 is a Tuesday: its week began on Monday the 14th.
    assert_eq!(
        bounds(Period::Week, &berlin, now).unwrap(),
        (
            at("2026-12-14T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2026-12-21T00:00:00+01:00[Europe/Berlin]"))
        )
    );
    // December ends in the next year.
    assert_eq!(
        bounds(Period::Month, &berlin, now).unwrap(),
        (
            at("2026-12-01T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2027-01-01T00:00:00+01:00[Europe/Berlin]"))
        )
    );
    assert_eq!(bounds(Period::Total, &berlin, now).unwrap(), (0, None));
    // A Monday is the first day of its own week, and a Sunday the last of the week before.
    let monday = at("2026-12-14T00:00:00+01:00[Europe/Berlin]");
    assert_eq!(bounds(Period::Week, &berlin, monday).unwrap().0, monday);
    assert_eq!(
        bounds(Period::Week, &berlin, monday - 1).unwrap(),
        (at("2026-12-07T00:00:00+01:00[Europe/Berlin]"), Some(monday))
    );
}

#[test]
fn the_first_and_last_second_of_a_month_are_in_that_month_whatever_its_length() {
    let utc = tz("UTC");
    for (first, next) in [
        ("2027-01-01", "2027-02-01"),
        ("2027-02-01", "2027-03-01"),
        // a leap year's February
        ("2028-02-01", "2028-03-01"),
        ("2026-12-01", "2027-01-01"),
    ] {
        let (start, end) = (
            at(&format!("{first}T00:00:00+00:00[UTC]")),
            at(&format!("{next}T00:00:00+00:00[UTC]")),
        );
        for now in [start, start + 86_400 * 14, end - 1] {
            assert_eq!(
                bounds(Period::Month, &utc, now).unwrap(),
                (start, Some(end)),
                "{first} at {now}"
            );
        }
        assert_eq!(bounds(Period::Month, &utc, end).unwrap().0, end);
    }
    assert_eq!(
        (at("2028-03-01T00:00:00+00:00[UTC]") - at("2028-02-01T00:00:00+00:00[UTC]")) / 86_400,
        29
    );
}

#[test]
fn the_same_moment_is_in_another_day_and_month_in_another_time_zone() {
    // 23:30 on 30 November in New York is 05:30 on 1 December in Berlin and 13:30 that day in Tokyo.
    let now = at("2026-11-30T23:30:00-05:00[America/New_York]");
    let (ny, tokyo) = (tz("America/New_York"), tz("Asia/Tokyo"));
    assert_eq!(
        bounds(Period::Month, &ny, now).unwrap().0,
        at("2026-11-01T00:00:00-04:00[America/New_York]")
    );
    assert_eq!(
        bounds(Period::Month, &tokyo, now).unwrap().0,
        at("2026-12-01T00:00:00+09:00[Asia/Tokyo]")
    );
    assert_eq!(
        bounds(Period::Day, &tokyo, now).unwrap().0,
        at("2026-12-01T00:00:00+09:00[Asia/Tokyo]")
    );
    assert_eq!(
        bounds(Period::Day, &ny, now).unwrap().1,
        Some(now + 30 * 60)
    );
}

#[test]
fn a_day_in_which_the_clocks_change_is_23_or_25_hours_and_its_week_and_month_follow() {
    let berlin = tz("Europe/Berlin");
    // Clocks go forward on 28 March 2027 (02:00 -> 03:00) and back on 31 October 2027 (03:00 -> 02:00).
    let spring = bounds(
        Period::Day,
        &berlin,
        at("2027-03-28T12:00:00+02:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(spring.0, at("2027-03-28T00:00:00+01:00[Europe/Berlin]"));
    assert_eq!(spring.1.unwrap() - spring.0, 23 * 3600);
    let autumn = bounds(
        Period::Day,
        &berlin,
        at("2027-10-31T12:00:00+01:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(autumn.1.unwrap() - autumn.0, 25 * 3600);
    // The hour that comes twice is in the one day both times.
    for twice in [
        "2027-10-31T02:30:00+02:00[Europe/Berlin]",
        "2027-10-31T02:30:00+01:00[Europe/Berlin]",
    ] {
        assert_eq!(bounds(Period::Day, &berlin, at(twice)).unwrap(), autumn);
    }
    // The week of the change is an hour short, and still Monday to Monday at midnight.
    let week = bounds(
        Period::Week,
        &berlin,
        at("2027-03-28T12:00:00+02:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(
        week,
        (
            at("2027-03-22T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2027-03-29T00:00:00+02:00[Europe/Berlin]"))
        )
    );
    assert_eq!(week.1.unwrap() - week.0, 7 * 86_400 - 3600);
    // March starts in winter time and ends in summer time.
    let month = bounds(
        Period::Month,
        &berlin,
        at("2027-03-30T12:00:00+02:00[Europe/Berlin]"),
    )
    .unwrap();
    assert_eq!(
        month,
        (
            at("2027-03-01T00:00:00+01:00[Europe/Berlin]"),
            Some(at("2027-04-01T00:00:00+02:00[Europe/Berlin]"))
        )
    );
}

#[test]
fn where_the_clocks_skip_midnight_the_day_starts_at_the_first_time_there_is() {
    // In Santiago the clocks went from 24:00 on 5 September 2026 straight to 01:00 on the 6th.
    let santiago = tz("America/Santiago");
    let noon = at("2026-09-06T12:00:00-03:00[America/Santiago]");
    let (start, end) = bounds(Period::Day, &santiago, noon).unwrap();
    assert_eq!(start, at("2026-09-06T01:00:00-03:00[America/Santiago]"));
    assert_eq!(end.unwrap() - start, 23 * 3600);
    // The second before it is the day before.
    assert_eq!(
        bounds(Period::Day, &santiago, start - 1).unwrap().1,
        Some(start)
    );
}

#[test]
fn a_budget_is_read_from_its_table_and_a_wrong_one_is_refused_with_why() {
    let b = Budget::parse(
        "claude-month",
        &text("account:claude", "usd", "12.5", "month"),
    )
    .unwrap();
    assert_eq!(
        (
            b.scope.clone(),
            b.measure,
            b.limit,
            b.period,
            b.warn_at,
            b.tz.clone()
        ),
        (
            Scope::Account("claude".into()),
            Measure::Usd,
            12.5,
            Period::Month,
            80,
            None
        )
    );
    assert_eq!(b.in_words(), "$12.50 this month for account:claude");
    let mut full = text("workflow:acme/build-and-review", "turns", "40", "week");
    full.tz = "Europe/Berlin".into();
    full.warn_at = "50".into();
    let b = Budget::parse("wf", &full).unwrap();
    assert_eq!(
        b.scope,
        Scope::Workflow {
            org: "acme".into(),
            id: "build-and-review".into()
        }
    );
    assert_eq!((b.warn_at, b.tz.as_deref()), (50, Some("Europe/Berlin")));
    assert_eq!(b.scope.text(), "workflow:acme/build-and-review");
    for (id, t, why) in [
        ("Month", text("item", "usd", "1", "day"), "lower-case"),
        ("a", text("", "usd", "1", "day"), "needs its scope"),
        ("a", text("item", "usd", "", "day"), "needs its limit"),
        ("a", text("project:x", "usd", "1", "day"), "scope is"),
        ("a", text("account:", "usd", "1", "day"), "scope is"),
        ("a", text("workflow:acme", "usd", "1", "day"), "scope is"),
        ("a", text("items", "usd", "1", "day"), "scope is"),
        ("a", text("item", "eur", "1", "day"), "measure is"),
        ("a", text("item", "usd", "1", "year"), "period is"),
        ("a", text("item", "usd", "0", "day"), "above 0"),
        ("a", text("item", "usd", "-3", "day"), "above 0"),
        ("a", text("item", "usd", "lots", "day"), "above 0"),
        ("a", text("item", "usd", "inf", "day"), "above 0"),
        ("a", text("item", "turns", "2.5", "day"), "whole number"),
        ("a", text("item", "tokens", "0.5", "day"), "whole number"),
    ] {
        let got = Budget::parse(id, &t).unwrap_err();
        assert!(got.contains(why), "{t:?}: {got}");
    }
    for (warn, why) in [("0", "1 to 100"), ("101", "1 to 100"), ("most", "1 to 100")] {
        let mut t = text("item", "usd", "1", "day");
        t.warn_at = warn.into();
        assert!(Budget::parse("a", &t).unwrap_err().contains(why));
    }
    let mut t = text("item", "usd", "1", "day");
    t.tz = "Europe/Atlantis".into();
    assert!(Budget::parse("a", &t)
        .unwrap_err()
        .contains("not a time zone"));
}

#[test]
fn a_scope_counts_the_turns_it_names_and_no_others() {
    let turn = Turn {
        task_id: 7,
        org: "acme".into(),
        account: "work".into(),
        workflow: "build".into(),
    };
    let m = |scope: &str| Scope::parse(scope).unwrap().matches(&turn);
    assert!(m("account:work") && !m("account:claude") && !m("account:acme"));
    assert!(m("org:acme") && !m("org:default") && !m("org:work"));
    assert!(m("item"));
    assert!(m("workflow:acme/build") && !m("workflow:default/build") && !m("workflow:acme/review"));
}

fn meter() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(db::SCHEMA).unwrap();
    conn
}

/// One ended turn: `cost` and `tokens` none is "the program did not say".
#[allow(clippy::too_many_arguments)]
fn ran(
    conn: &Connection,
    turn: i64,
    task: i64,
    org: &str,
    account: &str,
    workflow: &str,
    ts: i64,
    cost: Option<f64>,
    tokens: Option<i64>,
) {
    let t = Turn {
        task_id: task,
        org: org.into(),
        account: account.into(),
        workflow: workflow.into(),
    };
    meter_start(conn, turn, &t, 1, "claude", "doing", "person", ts).unwrap();
    let r = Reported {
        model: "m".into(),
        tokens: tokens.map(|n| Tokens {
            input: n,
            ..Tokens::default()
        }),
        cost_usd: cost,
        no_cost: if cost.is_none() {
            "it reports no cost".into()
        } else {
            String::new()
        },
        no_tokens: if tokens.is_none() {
            "it reports no tokens".into()
        } else {
            String::new()
        },
    };
    meter_end(conn, turn, "done", &r, ts + 5).unwrap();
}

#[test]
fn a_budget_adds_up_what_its_turns_reported_in_its_period_and_nothing_else() {
    let conn = meter();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    let last_month = at("2026-11-30T23:59:59+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        last_month,
        Some(9.0),
        Some(900),
    );
    ran(
        &conn,
        2,
        1,
        "acme",
        "claude",
        "build",
        now - 86_400 * 3,
        Some(1.5),
        Some(100),
    );
    ran(
        &conn,
        3,
        2,
        "acme",
        "work",
        "review",
        now - 3600,
        Some(2.0),
        Some(200),
    );
    ran(
        &conn,
        4,
        3,
        "default",
        "claude",
        "simple",
        now - 60,
        Some(0.25),
        Some(50),
    );
    let b = |scope: &str, measure: &str, limit: &str, period: &str| {
        let mut t = text(scope, measure, limit, period);
        t.tz = "UTC".into();
        Budget::parse("b", &t).unwrap()
    };
    let spent = |b: &Budget, item| status(&conn, b, item, now).unwrap();
    // By account, org, workflow: this month's turns only; `total` takes last month's too.
    assert_eq!(
        spent(&b("account:claude", "usd", "10", "month"), None).spent,
        1.75
    );
    assert_eq!(
        spent(&b("account:claude", "usd", "10", "total"), None).spent,
        10.75
    );
    assert_eq!(spent(&b("org:acme", "usd", "10", "month"), None).spent, 3.5);
    assert_eq!(
        spent(&b("workflow:acme/build", "usd", "10", "month"), None).spent,
        1.5
    );
    assert_eq!(spent(&b("org:acme", "usd", "10", "day"), None).spent, 2.0);
    assert_eq!(
        spent(&b("org:acme", "tokens", "1000", "month"), None).spent,
        300.0
    );
    assert_eq!(
        spent(&b("org:acme", "turns", "10", "month"), None).spent,
        2.0
    );
    // An item budget counts each item alone.
    let item = b("item", "usd", "2", "total");
    assert_eq!(spent(&item, Some(1)).spent, 10.5);
    assert_eq!(spent(&item, Some(2)).spent, 2.0);
    assert_eq!(spent(&item, Some(9)).spent, 0.0);
    // Percent, the warning and the stop.
    let org = b("org:acme", "usd", "4", "month");
    let s = spent(&org, None);
    assert!((s.percent(&org) - 87.5).abs() < 1e-9 && s.warns(&org) && !s.over(&org));
    let tight = b("org:acme", "usd", "3.5", "month");
    assert!(spent(&tight, None).over(&tight) && !spent(&tight, None).warns(&tight));
    let wide = b("org:acme", "usd", "100", "month");
    assert!(!spent(&wide, None).warns(&wide) && !spent(&wide, None).over(&wide));
    // A turn that is still running is a turn, and has reported nothing yet: it is in no sum and in no
    // list of turns that reported nothing.
    let t = Turn {
        task_id: 2,
        org: "acme".into(),
        account: "work".into(),
        workflow: "review".into(),
    };
    meter_start(&conn, 5, &t, 1, "claude", "doing", "person", now - 1).unwrap();
    assert_eq!(
        spent(&b("org:acme", "turns", "10", "month"), None).spent,
        3.0
    );
    let s = spent(&b("org:acme", "usd", "10", "month"), None);
    assert_eq!((s.spent, s.turns, s.unknown.len()), (3.5, 3, 0));
    // A turn whose program never started (the sandbox ended before it) used nothing and counts nowhere: not
    // as a turn, and not as one that reported nothing.
    meter_start(&conn, 6, &t, 1, "claude", "doing", "person", now - 1).unwrap();
    let nothing = Reported {
        no_cost: "the program did not start".into(),
        no_tokens: "the program did not start".into(),
        ..Reported::default()
    };
    meter_end(&conn, 6, NOT_STARTED, &nothing, now).unwrap();
    assert_eq!(
        spent(&b("org:acme", "turns", "10", "month"), None).spent,
        3.0
    );
    let s = spent(&b("org:acme", "usd", "10", "month"), None);
    assert_eq!((s.spent, s.turns, s.unknown.len()), (3.5, 3, 0));
}

#[test]
fn turns_a_person_allowed_hold_for_the_period_and_the_item_they_were_given_for() {
    let conn = meter();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        now - 50,
        Some(6.0),
        Some(10),
    );
    ran(
        &conn,
        2,
        2,
        "acme",
        "claude",
        "build",
        now - 40,
        Some(1.0),
        Some(10),
    );
    let mut t = text("org:acme", "usd", "5", "day");
    t.tz = "UTC".into();
    let org = Budget::parse("org", &t).unwrap();
    let s = status(&conn, &org, None, now).unwrap();
    assert!(s.over(&org) && s.allowed_left == 0);
    assert_eq!(view(&conn, &org, now).unwrap()["state"], "stopped");
    let allow = |budget: &str, start: i64, item: i64, turns: i64, used: i64| {
        conn.execute(
            "INSERT INTO budget_allowed (budget, period_start, item, turns, used, ts) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![budget, start, item, turns, used],
        )
        .unwrap();
    };
    // Two allowed today, one of them used; three allowed yesterday are yesterday's.
    allow("org", s.start, 0, 2, 1);
    allow("org", s.start - 86_400, 0, 3, 0);
    allow("other", s.start, 0, 9, 0);
    assert_eq!(status(&conn, &org, None, now).unwrap().allowed_left, 1);
    assert_eq!(view(&conn, &org, now).unwrap()["state"], "allowed");
    assert_eq!(
        status(&conn, &org, None, now + 86_400)
            .unwrap()
            .allowed_left,
        0
    );
    // For a budget of each item, an allowance is the one item's.
    t.scope = "item".into();
    let item = Budget::parse("each", &t).unwrap();
    allow("each", s.start, 1, 4, 0);
    assert_eq!(status(&conn, &item, Some(1), now).unwrap().allowed_left, 4);
    assert_eq!(status(&conn, &item, Some(2), now).unwrap().allowed_left, 0);
    let v = view(&conn, &item, now).unwrap();
    let states: Vec<_> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["item"].as_i64().unwrap(), i["state"].as_str().unwrap()))
        .collect();
    assert_eq!(states, [(1, "allowed"), (2, "ok")]);
}

#[test]
fn a_turn_that_reported_no_cost_is_unknown_and_never_zero() {
    let conn = meter();
    let now = at("2026-12-15T10:00:00+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "copilot",
        "build",
        now - 50,
        None,
        None,
    );
    ran(
        &conn,
        2,
        1,
        "acme",
        "copilot",
        "build",
        now - 40,
        None,
        None,
    );
    ran(
        &conn,
        3,
        1,
        "acme",
        "claude",
        "build",
        now - 30,
        Some(1.0),
        Some(10),
    );
    let mut t = text("account:copilot", "usd", "5", "month");
    t.tz = "UTC".into();
    let b = Budget::parse("b", &t).unwrap();
    let s = status(&conn, &b, None, now).unwrap();
    assert_eq!(
        s.unknown,
        [Unknown {
            account: "copilot".into(),
            turns: 2,
            why: "it reports no cost".into()
        }]
    );
    assert!(!s.over(&b) && !s.warns(&b));
    let v = view(&conn, &b, now).unwrap();
    assert!(v["spent"].is_null() && v["percent"].is_null(), "{v}");
    assert_eq!(v["unmeasured"][0]["turns"], 2);
    assert!(budget_line(&v).contains("cannot be measured"));
    // In an organization's budget the reported part is a number, and the rest is said beside it.
    t.scope = "org:acme".into();
    let org = Budget::parse("b", &t).unwrap();
    let v = view(&conn, &org, now).unwrap();
    assert_eq!(
        (v["spent"].as_f64(), v["percent"].as_f64()),
        (Some(1.0), Some(20.0))
    );
    assert_eq!(v["unmeasured"][0]["account"], "copilot");
    // Turns can always be counted.
    t.measure = "turns".into();
    let turns = Budget::parse("b", &t).unwrap();
    let s = status(&conn, &turns, None, now).unwrap();
    assert_eq!((s.spent, s.unknown.len()), (3.0, 0));
    // What an account's last turn reported.
    assert_eq!(
        account_reported(&conn, "copilot", Measure::Usd).unwrap(),
        Err("it reports no cost".into())
    );
    assert_eq!(
        account_reported(&conn, "claude", Measure::Usd).unwrap(),
        Ok(true)
    );
    assert_eq!(
        account_reported(&conn, "new", Measure::Usd).unwrap(),
        Ok(false)
    );
    assert_eq!(
        account_reported(&conn, "copilot", Measure::Turns).unwrap(),
        Ok(true)
    );
}

#[test]
fn usage_is_added_up_by_account_org_item_model_and_day_with_what_was_not_reported_beside_it() {
    let conn = meter();
    let utc = tz("UTC");
    let day = at("2026-12-14T23:00:00+00:00[UTC]");
    ran(
        &conn,
        1,
        1,
        "acme",
        "claude",
        "build",
        day,
        Some(1.0),
        Some(10),
    );
    ran(
        &conn,
        2,
        1,
        "acme",
        "copilot",
        "build",
        day + 7200,
        None,
        None,
    );
    ran(
        &conn,
        3,
        2,
        "default",
        "claude",
        "simple",
        day + 7300,
        Some(0.5),
        Some(5),
    );
    let by = |by: &str, since: i64| usage(&conn, by, since, &utc).unwrap();
    let accounts = by("account", 0);
    assert_eq!(accounts.len(), 2);
    assert_eq!(
        (
            accounts[0]["account"].as_str(),
            accounts[0]["turns"].as_i64(),
            accounts[0]["cost_usd"].as_f64(),
            accounts[0]["input_tokens"].as_i64()
        ),
        (Some("claude"), Some(2), Some(1.5), Some(15))
    );
    assert!(accounts[1]["cost_usd"].is_null() && accounts[1]["input_tokens"].is_null());
    assert_eq!(
        (
            accounts[1]["turns_without_cost"].as_i64(),
            accounts[1]["turns_without_tokens"].as_i64()
        ),
        (Some(1), Some(1))
    );
    let days = by("day", 0);
    assert_eq!(
        days.iter()
            .map(|d| (d["day"].as_str().unwrap(), d["turns"].as_i64().unwrap()))
            .collect::<Vec<_>>(),
        [("2026-12-14", 1), ("2026-12-15", 2)]
    );
    // In Tokyo all three are on the 15th.
    assert_eq!(usage(&conn, "day", 0, &tz("Asia/Tokyo")).unwrap().len(), 1);
    assert_eq!(by("org", 0).len(), 2);
    assert_eq!(by("item", 0)[0]["item"], 1);
    assert_eq!(by("account", day + 7000)[0]["turns"], 1);
    // The model each turn's program said it used.
    let models = by("model", 0);
    assert_eq!(
        (
            models.len(),
            models[0]["model"].as_str(),
            models[0]["turns"].as_i64()
        ),
        (1, Some("m"), Some(3))
    );
    assert!(usage(&conn, "project", 0, &utc)
        .unwrap_err()
        .contains("by is"));
    assert_eq!(
        since_of("2026-12-15", &utc).unwrap(),
        at("2026-12-15T00:00:00+00:00[UTC]")
    );
    assert_eq!(since_of("1700000000", &utc).unwrap(), 1_700_000_000);
    assert!(since_of("yesterday", &utc).is_err());
    assert!(usage_table("model", &models).starts_with("last model"));
    let table = usage_table("account", &accounts);
    assert!(
        table.contains("unknown")
            && table.contains("1.5000")
            && table.contains("cost: 1, tokens: 1 turns"),
        "{table}"
    );
}
