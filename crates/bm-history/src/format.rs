//! Localized (RU/EN) presentation of history and comparison values. The same
//! formatter is used by desktop tests and Android via JNI to guarantee the
//! §11.3 table and summary text match on both clients.
use crate::compare::*;
use bm_domain::DelayBoundary;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryLang {
    Ru,
    En,
}
impl HistoryLang {
    fn comma(self) -> bool {
        self == Self::Ru
    }
    fn ms(self) -> &'static str {
        match self {
            Self::Ru => "мс",
            Self::En => "ms",
        }
    }
}

pub fn fmt_decimal(lang: HistoryLang, value: f64, min_dec: usize, max_dec: usize) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let mut s = format!("{:.*}", max_dec, value.abs());
    if max_dec > min_dec {
        let dot = s.find('.').unwrap_or(s.len());
        let mut end = s.len();
        while end > dot + 1 + min_dec && s.as_bytes()[end - 1] == b'0' {
            end -= 1;
        }
        if min_dec == 0 && end == dot + 1 {
            end = dot;
        }
        s.truncate(end);
    }
    if lang.comma() {
        s = s.replace('.', ",");
    }
    s
}
fn sign(lang: HistoryLang, negative: bool) -> &'static str {
    let _ = lang;
    if negative { "−" } else { "" }
}
fn signed(lang: HistoryLang, value: f64, min_dec: usize, max_dec: usize, eps: f64) -> String {
    if value.abs() < eps {
        return fmt_decimal(lang, 0.0, min_dec, max_dec);
    }
    let body = fmt_decimal(lang, value, min_dec, max_dec);
    if value > 0.0 {
        format!("+{body}")
    } else {
        format!("{}{body}", sign(lang, true))
    }
}

pub fn format_time_us(us: i64, lang: HistoryLang, approx: bool) -> String {
    let ms = us as f64 / 1000.0;
    let body = fmt_decimal(lang, ms, 0, 3);
    let prefix = if approx { "≈ " } else { "" };
    format!("{prefix}{body} {}", lang.ms())
}
pub fn format_time_delta_ms(delta_ms: f64, lang: HistoryLang) -> String {
    if delta_ms == 0.0 || delta_ms.abs() < 0.0005 {
        format!("0 {}", lang.ms())
    } else {
        let s = signed(lang, delta_ms, 0, 3, 0.0005);
        format!("{s} {}", lang.ms())
    }
}
fn format_pct_ratio(num: i64, den: i64, lang: HistoryLang, delta: bool, eps: f64) -> String {
    if den <= 0 {
        return "—".into();
    }
    let pct = 100.0 * num as f64 / den as f64;
    let body = if delta {
        signed(lang, pct, 2, 4, eps)
    } else {
        fmt_decimal(lang, pct, 2, 4)
    };
    match lang {
        HistoryLang::Ru => format!("{body} %"),
        HistoryLang::En => format!("{body}%"),
    }
}
pub fn format_pp_delta(delta_pp: f64, lang: HistoryLang) -> String {
    if delta_pp != 0.0 && delta_pp.abs() < 0.00005 {
        let s = if delta_pp > 0.0 { "+" } else { "−" };
        return match lang {
            HistoryLang::Ru => format!("{s}менее 0,0001 п. п."),
            HistoryLang::En => format!("{s}less than 0.0001 pp"),
        };
    }
    let body = signed(lang, delta_pp, 2, 4, 0.00005);
    match lang {
        HistoryLang::Ru => format!("{body} п. п."),
        HistoryLang::En => format!("{body} pp"),
    }
}

pub fn metric_label(key: MetricKey, lang: HistoryLang) -> String {
    let (ru, en) = match key {
        MetricKey::DelayP50 => ("p50 задержки", "Latency p50"),
        MetricKey::DelayMean => ("Средняя задержка", "Mean latency"),
        MetricKey::DelayP95 => ("p95 задержки", "Latency p95"),
        MetricKey::DelayMax => ("Максимум задержки", "Max latency"),
        MetricKey::LossPct => ("Потери к сроку", "Loss at deadline"),
        MetricKey::Underruns => ("Опустошения за сеанс", "Underruns for session"),
        MetricKey::UnderrunsPerMinute => ("Опустошения в минуту", "Underruns per minute"),
        MetricKey::Overruns => ("Переполнения за сеанс", "Overruns for session"),
        MetricKey::OverrunsPerMinute => ("Переполнения в минуту", "Overruns per minute"),
        MetricKey::RttMean => ("RTT, среднее", "Mean RTT"),
        MetricKey::JitterP95 => ("Джиттер p95", "Jitter p95"),
        MetricKey::BufferFill => ("Последнее заполнение", "Last fill"),
        MetricKey::BufferTarget => ("Последняя цель буфера", "Last buffer target"),
        MetricKey::Samples => ("Достоверные оценки задержки N", "Valid latency samples N"),
        MetricKey::Expected => ("Ожидалось позиций", "Expected positions"),
        MetricKey::Missing => ("Пропущено к сроку", "Missing at deadline"),
    };
    match lang {
        HistoryLang::Ru => ru.into(),
        HistoryLang::En => en.into(),
    }
}

pub fn format_value(key: MetricKey, value: &MetricValue, lang: HistoryLang) -> String {
    let approx = key.is_quantile() && matches!(value, MetricValue::TimeUs(_));
    match value {
        MetricValue::TimeUs(us) => format_time_us(*us, lang, approx),
        MetricValue::Count(v) => v.to_string(),
        MetricValue::Loss { missing, expected } => {
            let pct = format_pct_ratio(*missing, *expected, lang, false, 0.0);
            format!("{missing} / {expected} · {pct}")
        }
        MetricValue::RatePerMinute { count, active_us } => {
            if *active_us <= 0 {
                return "—".into();
            }
            let rate = *count as f64 * 60_000_000.0 / *active_us as f64;
            fmt_decimal(lang, rate, 0, 2)
        }
    }
}

pub fn format_delta(key: MetricKey, delta: f64, lang: HistoryLang) -> String {
    match key {
        MetricKey::LossPct => format_pp_delta(delta, lang),
        MetricKey::Underruns | MetricKey::Overruns => {
            if delta.abs() < 0.5 {
                "0".into()
            } else {
                signed(lang, delta, 0, 0, 0.0)
            }
        }
        MetricKey::UnderrunsPerMinute | MetricKey::OverrunsPerMinute => {
            signed(lang, delta, 0, 2, 0.005)
        }
        MetricKey::Expected | MetricKey::Missing => signed(lang, delta, 0, 0, 0.0),
        _ => format_time_delta_ms(delta, lang),
    }
}

pub fn reason_text(reason: CompareReason, lang: HistoryLang) -> String {
    let (ru, en) = match reason {
        CompareReason::NoCommonDirection => {
            ("Нет общего направления", "No matching audio direction")
        }
        CompareReason::BoundaryMismatch => (
            "Разные границы измерения",
            "Different measurement boundaries",
        ),
        CompareReason::BoundaryMissing => (
            "Граница измерения недоступна",
            "Measurement boundary unavailable",
        ),
        CompareReason::NoSamples => ("Нет пригодных проб", "No valid samples"),
        CompareReason::NoDenominator => ("Нет знаменателя", "No denominator"),
        CompareReason::Incomplete => ("Данные за часть сеанса", "Partial session data"),
        CompareReason::MethodMismatch => ("Метод расчёта отличается", "Calculation method differs"),
        CompareReason::PeerUnsupported => (
            "Второе устройство не передаёт итог",
            "The other device doesn’t send session totals",
        ),
        CompareReason::MissingValue => ("Нет данных", "No data"),
        CompareReason::Unknown => ("Неизвестный показатель", "Unknown metric"),
    };
    match lang {
        HistoryLang::Ru => ru.into(),
        HistoryLang::En => en.into(),
    }
}

pub fn boundary_label(b: Option<DelayBoundary>, lang: HistoryLang) -> String {
    match b {
        Some(DelayBoundary::App) => match lang {
            HistoryLang::Ru => "Между приложениями".into(),
            HistoryLang::En => "Between apps".into(),
        },
        Some(DelayBoundary::System) => match lang {
            HistoryLang::Ru => "От захвата до выхода системы".into(),
            HistoryLang::En => "Full system path".into(),
        },
        None => "—".into(),
    }
}

pub fn condition_label(field: ConditionField, lang: HistoryLang) -> String {
    let (ru, en) = match field {
        ConditionField::AppVersion => ("Версия приложения", "App version"),
        ConditionField::Os => ("Платформа", "OS"),
        ConditionField::Transport => ("Способ связи", "Transport"),
        ConditionField::Duplex => ("Два направления", "Duplex"),
        ConditionField::Capture => ("Тип записи", "Capture"),
        ConditionField::Preset => ("Режим буфера", "Buffer mode"),
        ConditionField::DurationActiveUs => ("Активная длительность", "Active duration"),
        ConditionField::RouteClass => ("Класс маршрута", "Route class"),
        ConditionField::SummariesNegotiated => ("Обмен сводками", "Session totals negotiated"),
    };
    match lang {
        HistoryLang::Ru => ru.into(),
        HistoryLang::En => en.into(),
    }
}
pub fn condition_value(field: ConditionField, raw: &str, lang: HistoryLang) -> String {
    match field {
        ConditionField::Transport => match raw {
            "wifi_lan" => match lang {
                HistoryLang::Ru => "Wi-Fi".into(),
                HistoryLang::En => "Wi-Fi".into(),
            },
            "usb_adb" => match lang {
                HistoryLang::Ru => "USB с отладкой (ADB)".into(),
                HistoryLang::En => "USB with debugging (ADB)".into(),
            },
            "usb_network" => match lang {
                HistoryLang::Ru => "USB без отладки".into(),
                HistoryLang::En => "USB without debugging".into(),
            },
            _ => match lang {
                HistoryLang::Ru => "Нет данных".into(),
                HistoryLang::En => "No data".into(),
            },
        },
        ConditionField::Os => match raw {
            "Linux" => "Linux".into(),
            "Windows" => "Windows".into(),
            "Android" => "Android".into(),
            _ => match lang {
                HistoryLang::Ru => "Нет данных".into(),
                HistoryLang::En => "No data".into(),
            },
        },
        ConditionField::Capture => match raw {
            "CurrentSlice" => match lang {
                HistoryLang::Ru => "Срез до момента сохранения".into(),
                HistoryLang::En => "Slice up to save".into(),
            },
            "Completed" => match lang {
                HistoryLang::Ru => "Завершённый сеанс".into(),
                HistoryLang::En => "Completed session".into(),
            },
            "Interrupted" => match lang {
                HistoryLang::Ru => "Прервано".into(),
                HistoryLang::En => "Interrupted".into(),
            },
            _ => raw.into(),
        },
        ConditionField::Duplex | ConditionField::SummariesNegotiated => {
            let yes = raw == "true";
            match (lang, yes) {
                (HistoryLang::Ru, true) => "Да".into(),
                (HistoryLang::Ru, false) => "Нет".into(),
                (HistoryLang::En, true) => "Yes".into(),
                (HistoryLang::En, false) => "No".into(),
            }
        }
        ConditionField::Preset => match raw {
            "auto" => match lang {
                HistoryLang::Ru => "Авто".into(),
                HistoryLang::En => "Auto".into(),
            },
            "fast" => match lang {
                HistoryLang::Ru => "Малая задержка".into(),
                HistoryLang::En => "Low latency".into(),
            },
            "stable" => match lang {
                HistoryLang::Ru => "Устойчивый".into(),
                HistoryLang::En => "Stable".into(),
            },
            "mixed" => match lang {
                HistoryLang::Ru => "Несколько режимов".into(),
                HistoryLang::En => "Mixed modes".into(),
            },
            _ => match lang {
                HistoryLang::Ru => "Нет данных".into(),
                HistoryLang::En => "No data".into(),
            },
        },
        ConditionField::DurationActiveUs => {
            let us: i64 = raw.parse().unwrap_or(0);
            let secs = us as f64 / 1_000_000.0;
            let n = fmt_decimal(lang, secs, 1, 2);
            match lang {
                HistoryLang::Ru => format!("{n} с"),
                HistoryLang::En => format!("{n} s"),
            }
        }
        ConditionField::RouteClass => match raw {
            "BuiltInSpeaker" => match lang {
                HistoryLang::Ru => "Встроенный динамик".into(),
                HistoryLang::En => "Built-in speaker".into(),
            },
            "Wired" => match lang {
                HistoryLang::Ru => "Проводной".into(),
                HistoryLang::En => "Wired".into(),
            },
            "UsbAudio" => match lang {
                HistoryLang::Ru => "USB-аудио".into(),
                HistoryLang::En => "USB audio".into(),
            },
            "Unknown" => match lang {
                HistoryLang::Ru => "Неизвестно".into(),
                HistoryLang::En => "Unknown".into(),
            },
            _ => match lang {
                HistoryLang::Ru => "Нет данных".into(),
                HistoryLang::En => "No data".into(),
            },
        },
        _ => raw.into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormattedRow {
    pub label: String,
    pub a: String,
    pub b: String,
    pub delta: String,
    pub reason: Option<String>,
}
pub fn format_row(row: &MetricRow, lang: HistoryLang) -> FormattedRow {
    let a = row
        .a
        .as_ref()
        .map(|v| format_value(row.key, v, lang))
        .unwrap_or_else(|| "—".into());
    let b = row
        .b
        .as_ref()
        .map(|v| format_value(row.key, v, lang))
        .unwrap_or_else(|| "—".into());
    let delta = row
        .delta
        .map(|d| format_delta(row.key, d, lang))
        .unwrap_or_else(|| "—".into());
    FormattedRow {
        label: metric_label(row.key, lang),
        a,
        b,
        delta,
        reason: row.reason.map(|r| reason_text(r, lang)),
    }
}

/// Text summary for the §11.3 example. Normal direction uses comparative
/// wording; positive latency or negative loss changes use signed wording.
pub fn summary_sentence(cmp: &Comparison, lang: HistoryLang) -> String {
    let Some(dir) = cmp.directions.first() else {
        return reason_text(CompareReason::NoCommonDirection, lang);
    };
    let row = |k: MetricKey| dir.rows.iter().find(|r| r.key == k).unwrap();
    let p95 = row(MetricKey::DelayP95);
    let loss = row(MetricKey::LossPct);
    let p95_part = match p95.delta {
        Some(d) if d < -0.0005 => {
            let abs = fmt_decimal(lang, -d, 0, 3);
            match lang {
                HistoryLang::Ru => format!("задержка p95 меньше на {abs} {}", lang.ms()),
                HistoryLang::En => format!("p95 latency is {abs} {} lower", lang.ms()),
            }
        }
        Some(d) if d > 0.0005 => {
            let s = format_time_delta_ms(d, lang);
            match lang {
                HistoryLang::Ru => format!("задержка p95 изменяется на {s}"),
                HistoryLang::En => format!("p95 latency changes by {s}"),
            }
        }
        Some(_) => match lang {
            HistoryLang::Ru => "задержка p95 не изменилась".into(),
            HistoryLang::En => "p95 latency is unchanged".into(),
        },
        None => format!(
            "{}: {}",
            metric_label(MetricKey::DelayP95, lang),
            p95.reason
                .map(|r| reason_text(r, lang))
                .unwrap_or_else(|| "—".into())
        ),
    };
    let loss_part = match loss.delta {
        Some(d) if d > 0.00005 => {
            let body = fmt_decimal(lang, d, 2, 4);
            match lang {
                HistoryLang::Ru => format!("Потери выше на {body} процентного пункта"),
                HistoryLang::En => format!("Loss is {body} percentage points higher"),
            }
        }
        Some(d) if d < -0.00005 => {
            let body = format_pp_delta(d, lang);
            match lang {
                HistoryLang::Ru => format!("Потери изменяются на {body}"),
                HistoryLang::En => format!("Loss changes by {body}"),
            }
        }
        Some(_) => match lang {
            HistoryLang::Ru => "Потери не изменились".into(),
            HistoryLang::En => "Loss is unchanged".into(),
        },
        None => format!(
            "{}: {}",
            metric_label(MetricKey::LossPct, lang),
            loss.reason
                .map(|r| reason_text(r, lang))
                .unwrap_or_else(|| "—".into())
        ),
    };
    let tail = if loss_part.ends_with('.') { "" } else { "." };
    match lang {
        HistoryLang::Ru => format!("В сеансе B {p95_part}. {loss_part}{tail}"),
        HistoryLang::En => format!("In session B, {p95_part}. {loss_part}{tail}"),
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct CompareRowView {
    pub key: String,
    pub label: String,
    pub a: String,
    pub b: String,
    pub delta: String,
    pub reason: Option<String>,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct CompareConditionView {
    pub label: String,
    pub a: String,
    pub b: String,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct CompareDirectionView {
    pub direction: String,
    pub boundary: Option<String>,
    pub boundary_a: String,
    pub boundary_b: String,
    pub complete_a: bool,
    pub complete_b: bool,
    pub available_boundaries: Vec<i64>,
    pub rows: Vec<CompareRowView>,
    pub sentence: String,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct CompareView {
    pub sentence: String,
    pub conditions: Vec<CompareConditionView>,
    pub notes: Vec<String>,
    pub common_directions: Vec<String>,
    pub directions: Vec<CompareDirectionView>,
}
fn mode_key(m: bm_domain::Mode) -> &'static str {
    match m {
        bm_domain::Mode::Mic => "mic",
        bm_domain::Mode::Speakers => "speakers",
    }
}
pub fn comparison_view(
    a: &crate::model::SavedSession,
    b: &crate::model::SavedSession,
    boundary_pref: Option<DelayBoundary>,
    lang: HistoryLang,
) -> CompareView {
    let cmp = compare_sessions(a, b, boundary_pref);
    let conditions = cmp
        .conditions
        .iter()
        .map(|c| CompareConditionView {
            label: condition_label(c.field, lang),
            a: condition_value(c.field, &c.a, lang),
            b: condition_value(c.field, &c.b, lang),
        })
        .collect();
    let mut directions = Vec::new();
    for dc in &cmp.directions {
        let mut sub = cmp.clone();
        sub.directions = vec![dc.clone()];
        let sentence = summary_sentence(&sub, lang);
        let rows = dc
            .rows
            .iter()
            .map(|r| {
                let f = format_row(r, lang);
                CompareRowView {
                    key: format!("{:?}", r.key),
                    label: f.label,
                    a: f.a,
                    b: f.b,
                    delta: f.delta,
                    reason: f.reason,
                }
            })
            .collect();
        directions.push(CompareDirectionView {
            direction: mode_key(dc.direction).into(),
            boundary: dc.boundary.map(|b| boundary_label(Some(b), lang)),
            boundary_a: boundary_label(dc.boundary_a, lang),
            boundary_b: boundary_label(dc.boundary_b, lang),
            complete_a: dc.complete_a,
            complete_b: dc.complete_b,
            available_boundaries: dc.available_boundaries.iter().map(|b| b.code()).collect(),
            rows,
            sentence,
        });
    }
    CompareView {
        sentence: summary_sentence(&cmp, lang),
        conditions,
        notes: cmp.notes.iter().map(|n| reason_text(*n, lang)).collect(),
        common_directions: cmp
            .common_directions
            .iter()
            .map(|m| mode_key(*m).into())
            .collect(),
        directions,
    }
}
pub fn comparison_view_json(
    a_json: &str,
    b_json: &str,
    boundary_code: i64,
    lang_code: i64,
) -> Result<String, String> {
    let a: crate::model::SavedSession =
        serde_json::from_str(a_json).map_err(|_| "history.corrupt".to_string())?;
    let b: crate::model::SavedSession =
        serde_json::from_str(b_json).map_err(|_| "history.corrupt".to_string())?;
    a.validate().map_err(|e| e.code().to_string())?;
    b.validate().map_err(|e| e.code().to_string())?;
    let pref = match boundary_code {
        0 => None,
        c => Some(DelayBoundary::from_code(c).ok_or_else(|| "compare.boundary".to_string())?),
    };
    let lang = if lang_code == 1 {
        HistoryLang::En
    } else {
        HistoryLang::Ru
    };
    serde_json::to_string(&comparison_view(&a, &b, pref, lang))
        .map_err(|_| "history.corrupt".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::compare_sessions;
    use crate::model::tests::sample_record;
    use bm_domain::TransportKind;

    #[test]
    fn example_11_3_both_locales_and_reverse() {
        let a = sample_record(TransportKind::WifiLan, 6, 34_000, 52_000, 8_000);
        let b = sample_record(TransportKind::UsbNetwork, 15, 26_000, 39_000, 4_000);
        let c = compare_sessions(&a, &b, None);
        let d = &c.directions[0];
        let p50 = format_row(
            d.rows
                .iter()
                .find(|r| r.key == MetricKey::DelayP50)
                .unwrap(),
            HistoryLang::Ru,
        );
        let p95 = format_row(
            d.rows
                .iter()
                .find(|r| r.key == MetricKey::DelayP95)
                .unwrap(),
            HistoryLang::Ru,
        );
        let loss = format_row(
            d.rows.iter().find(|r| r.key == MetricKey::LossPct).unwrap(),
            HistoryLang::Ru,
        );
        let rtt = format_row(
            d.rows.iter().find(|r| r.key == MetricKey::RttMean).unwrap(),
            HistoryLang::Ru,
        );
        assert_eq!(p50.a, "≈ 34 мс");
        assert_eq!(p95.a, "≈ 52 мс");
        assert_eq!(p95.b, "≈ 39 мс");
        assert_eq!(p95.delta, "−13 мс");
        assert_eq!(loss.a, "6 / 6000 · 0,10 %");
        assert_eq!(loss.b, "15 / 6000 · 0,25 %");
        assert_eq!(loss.delta, "+0,15 п. п.");
        assert_eq!(rtt.delta, "−4 мс");
        assert_eq!(
            summary_sentence(&c, HistoryLang::Ru),
            "В сеансе B задержка p95 меньше на 13 мс. Потери выше на 0,15 процентного пункта."
        );
        assert_eq!(
            summary_sentence(&c, HistoryLang::En),
            "In session B, p95 latency is 13 ms lower. Loss is 0.15 percentage points higher."
        );
        let rev = compare_sessions(&b, &a, None);
        let dr = &rev.directions[0];
        let p95r = format_row(
            dr.rows
                .iter()
                .find(|r| r.key == MetricKey::DelayP95)
                .unwrap(),
            HistoryLang::Ru,
        );
        let lossr = format_row(
            dr.rows
                .iter()
                .find(|r| r.key == MetricKey::LossPct)
                .unwrap(),
            HistoryLang::Ru,
        );
        assert_eq!(p95r.delta, "+13 мс");
        assert_eq!(lossr.delta, "−0,15 п. п.");
        assert_eq!(
            summary_sentence(&rev, HistoryLang::Ru),
            "В сеансе B задержка p95 изменяется на +13 мс. Потери изменяются на −0,15 п. п."
        );
        assert!(summary_sentence(&rev, HistoryLang::En).contains("+13 ms"));
        assert!(summary_sentence(&rev, HistoryLang::En).contains("−0.15 pp"));
    }

    #[test]
    fn small_loss_difference_and_no_negative_zero() {
        assert_eq!(
            format_pct_ratio(1, 1_000_000, HistoryLang::Ru, false, 0.0),
            "0,0001 %"
        );
        assert_eq!(
            format_pct_ratio(1, 1_000_000, HistoryLang::Ru, true, 0.0),
            "+0,0001 %"
        );
        assert_eq!(
            format_pp_delta(0.00001, HistoryLang::Ru),
            "+менее 0,0001 п. п."
        );
        assert_eq!(format_pp_delta(-0.0, HistoryLang::Ru), "0,00 п. п.");
        assert_eq!(format_time_delta_ms(-0.0, HistoryLang::Ru), "0 мс");
    }
}
