//! Custom-strategy artifact builder: DSL conditions → YAML strategy doc.
//!
//! Extracted from `main.rs`. Pure functions used by the
//! `/api/strategy/build` and `/api/strategy/preview` handlers.

use std::{
    fs,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use crate::{dsl, parser};

#[derive(Debug, Clone)]
pub(crate) struct BuiltStrategyArtifact {
    pub(crate) strategy_id: String,
    pub(crate) name: String,
    pub(crate) file_name: String,
    pub(crate) buy_dsl: String,
    pub(crate) sell_dsl: String,
    pub(crate) required_days: usize,
    pub(crate) yaml: String,
}

pub(crate) fn build_custom_strategy_artifact(
    raw_name: &str,
    buy_condition: &str,
    sell_condition: Option<&str>,
) -> Result<BuiltStrategyArtifact, String> {
    let strategy_name = raw_name.trim();
    if strategy_name.is_empty() {
        return Err("전략 이름이 비어 있습니다".to_string());
    }
    let buy_raw = buy_condition.trim();
    if buy_raw.is_empty() {
        return Err("매수 조건이 없습니다".to_string());
    }
    let buy = dsl::parse_condition(buy_raw, dsl::Logic::And).map_err(|err| err.to_string())?;
    let sell = match sell_condition
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => {
            Some(dsl::parse_condition(value, dsl::Logic::And).map_err(|err| err.to_string())?)
        }
        None => None,
    };

    let strategy_id = format!("custom_{}", sanitize_strategy_name(strategy_name));
    let file_name = format!("{strategy_id}.kis.yaml");
    let required_days = condition_required_days(&buy, "entry")?
        .max(sell.as_ref().map(|c| condition_required_days(c, "exit")).transpose()?.unwrap_or(10))
        .max(10);
    let buy_dsl = buy.to_string();
    let sell_dsl = sell
        .as_ref()
        .map(|condition| condition.to_string())
        .unwrap_or_default();

    let strategy_doc = parser::KisStrategy {
        version: Some("1.1".to_string()),
        watch_bot: None,
        ui: None,
        metadata: parser::Metadata {
            name: strategy_name.to_string(),
            description: Some(build_strategy_description(&buy_dsl, &sell_dsl)),
            author: Some("mytradingdesk builder".to_string()),
            tags: Some(vec!["custom".to_string(), "builder".to_string()]),
            ..Default::default()
        },
        strategy: parser::Strategy {
            // 빌더가 만드는 전략은 아직 진입 크기를 안 싣는다(전략 기본값 없음).
            position_sizing: None,
            order: None,
            id: strategy_id.clone(),
            category: "custom".to_string(),
            version: None,
            builder_mode: None,
            param_groups: None,
            params: None,
            state: None,
            graph: None,
            indicators: None,
            candlesticks: None,
            entry: Some(dsl_condition_to_logic_node(&buy)),
            trading: None,
            exit: sell.as_ref().map(dsl_condition_to_logic_node),
        },
        risk: None,
    };
    let yaml = parser::to_yaml_str(&strategy_doc).map_err(|err| err.to_string())?;

    Ok(BuiltStrategyArtifact {
        strategy_id,
        name: strategy_name.to_string(),
        file_name,
        buy_dsl,
        sell_dsl,
        required_days,
        yaml,
    })
}

fn build_strategy_description(buy_dsl: &str, sell_dsl: &str) -> String {
    let mut parts = vec![format!("매수: {buy_dsl}")];
    if !sell_dsl.trim().is_empty() {
        parts.push(format!("매도: {sell_dsl}"));
    }
    parts.join(" / ")
}

fn sanitize_strategy_name(raw: &str) -> String {
    let mut normalized = String::new();
    let mut previous_was_separator = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch.to_ascii_lowercase());
            previous_was_separator = false;
            continue;
        }
        if previous_was_separator {
            continue;
        }
        normalized.push('_');
        previous_was_separator = true;
    }
    let normalized = normalized.trim_matches('_').to_string();
    let mut sanitized = if normalized.is_empty() {
        "builder".to_string()
    } else {
        normalized
    };
    if sanitized
        .chars()
        .next()
        .map(|ch| ch.is_ascii_digit())
        .unwrap_or(false)
    {
        sanitized = format!("strategy_{sanitized}");
    }
    sanitized.chars().take(64).collect()
}

pub(crate) fn strategy_candidates(data_root: &str, id: &str) -> Vec<PathBuf> {
    let image_dir = template_location(
        "DEFAULT_TEMPLATES_DIR",
        "/opt/mytradingdesk/default-templates",
    );
    let legacy_manifest = template_location(
        "DEFAULT_TEMPLATES_LEGACY_MANIFEST",
        "/opt/mytradingdesk/default-templates-legacy.sha256",
    );
    strategy_candidates_with_defaults(data_root, id, &image_dir, &legacy_manifest)
}

fn template_location(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|value| !value.is_empty())
        .map_or_else(|| PathBuf::from(default), PathBuf::from)
}

/// `strategy_id`는 파일명 일부로 쓰이므로 `[A-Za-z0-9_-]+`(선택적 `custom:` 접두사)만 허용한다.
pub(crate) fn is_valid_strategy_id(id: &str) -> bool {
    let id = id.trim();
    let body = id.strip_prefix("custom:").unwrap_or(id);
    !body.is_empty()
        && body
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn strategy_candidates_with_defaults(
    data_root: &str,
    id: &str,
    image_dir: &Path,
    legacy_manifest: &Path,
) -> Vec<PathBuf> {
    if !is_valid_strategy_id(id) {
        return Vec::new();
    }
    let mut ids = vec![id.trim().to_string()];
    if let Some(custom_name) = id.trim().strip_prefix("custom:") {
        ids.push(format!("custom_{}", sanitize_strategy_name(custom_name)));
    }
    if let Some(custom_name) = id.trim().strip_prefix("custom_") {
        ids.push(format!("custom:{custom_name}"));
    }

    let mut candidates = Vec::new();
    let shared_dir = Path::new(data_root).join("shared/strategies");
    for alias in &ids {
        candidates.push(shared_dir.join(format!("{alias}.kis.yaml")));
        candidates.push(shared_dir.join(format!("{alias}.yaml")));
    }

    let disk_dir = Path::new(data_root).join("backtester/templates");
    let managed = disk_dir.join(".default-templates-managed.sha256");
    for alias in ids {
        let name = format!("{alias}.kis.yaml");
        let disk = disk_dir.join(&name);
        let image = image_dir.join(&name);
        let mut templates = [disk, image];
        if prefer_image_template(
            &templates[0],
            &templates[1],
            &name,
            &managed,
            legacy_manifest,
        ) {
            templates.swap(0, 1);
        }
        candidates.extend(
            templates
                .into_iter()
                .chain([
                    Path::new("backtester/templates").join(&name),
                    Path::new("../backtester/templates").join(&name),
                ])
                .filter(|path| fs::metadata(path).is_ok_and(|info| info.is_file())),
        );
    }
    candidates
}

fn prefer_image_template(
    disk: &Path,
    image: &Path,
    name: &str,
    managed: &Path,
    legacy: &Path,
) -> bool {
    let (Some((disk, metadata)), Some((image, _))) = (
        read_regular_template_file(disk),
        read_regular_template_file(image),
    ) else {
        return false;
    };
    if disk == image {
        return false;
    }
    let disk_sha = format!("{:x}", Sha256::digest(&disk));
    let pending = managed.with_file_name(".default-templates-pending.sha256");
    if let Some((data, _)) = read_regular_template_file(&pending) {
        if let Some(record) = template_manifest_row(&data, name) {
            let Ok(record) = std::str::from_utf8(record) else {
                return false;
            };
            let mut fields = record.split_ascii_whitespace();
            let (Some(new_sha), Some(old_id), Some(new_id)) =
                (fields.next(), fields.next(), fields.next())
            else {
                return false;
            };
            let staged_base = fields.next();
            if fields.next().is_some() {
                return false;
            }
            let (identity, previous_identity) = template_file_identities(&metadata);
            if identity == new_id && disk_sha == new_sha {
                return true;
            }
            if previous_identity != old_id
                || !staged_base.is_some_and(|staged_base| {
                    template_staging_witness_matches(&pending, name, staged_base, new_id, new_sha)
                })
            {
                return false;
            }
        }
    } else if !fs::symlink_metadata(&pending)
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return false;
    }

    if let Some((data, _)) = read_regular_template_file(managed) {
        if let Some(hash) = template_manifest_row(&data, name) {
            return hash == disk_sha.as_bytes();
        }
    } else if !fs::symlink_metadata(managed)
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return false;
    }

    let row = format!("{disk_sha}  {name}");
    read_regular_template_file(legacy).is_some_and(|(data, _)| {
        data.split(|byte| *byte == b'\n')
            .any(|line| line == row.as_bytes())
    })
}

fn template_staging_witness_matches(
    pending: &Path,
    name: &str,
    staged_base: &str,
    identity: &str,
    sha: &str,
) -> bool {
    let prefix = format!(".default-templates-staged.{name}.");
    if !staged_base.starts_with(&prefix)
        || staged_base.len() == prefix.len()
        || staged_base
            .bytes()
            .any(|byte| byte == b'/' || byte == b'\\' || byte.is_ascii_whitespace() || byte == 0x0b)
        || staged_base.ends_with(".kis.yaml")
    {
        return false;
    }
    read_regular_template_file(&pending.with_file_name(staged_base)).is_some_and(
        |(data, metadata)| {
            template_file_identities(&metadata).0 == identity
                && format!("{:x}", Sha256::digest(&data)) == sha
        },
    )
}

fn template_file_identities(metadata: &fs::Metadata) -> (String, String) {
    let current = format!("{}:{}:{}", metadata.ino(), metadata.len(), metadata.mtime());
    let previous = format!("{current}:{}", metadata.nlink());
    (current, previous)
}

fn template_manifest_row<'a>(data: &'a [u8], name: &str) -> Option<&'a [u8]> {
    data.split(|byte| *byte == b'\n').find_map(|line| {
        let separator = line.windows(2).position(|pair| pair == b"  ")?;
        (&line[separator + 2..] == name.as_bytes()).then_some(&line[..separator])
    })
}

fn read_regular_template_file(path: &Path) -> Option<(Vec<u8>, fs::Metadata)> {
    let expected = fs::symlink_metadata(path).ok()?;
    if !expected.is_file() {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if expected.ino() != metadata.ino() || expected.dev() != metadata.dev() {
        return None;
    }
    let mut data = Vec::new();
    file.read_to_end(&mut data).ok()?;
    Some((data, metadata))
}

fn dsl_condition_to_logic_node(condition: &dsl::Condition) -> parser::LogicNode {
    parser::LogicNode {
        logic: match condition.logic {
            dsl::Logic::And => "AND".to_string(),
            dsl::Logic::Or => "OR".to_string(),
        },
        negate: false,
        groups: Vec::new(),
        conditions: condition
            .exprs
            .iter()
            .map(|expr| parser::Condition {
                indicator: operand_to_string(&expr.left),
                operator: relop_to_string(&expr.op).to_string(),
                compare_to: match expr.right {
                    dsl::Operand::Number(_) => None,
                    _ => Some(operand_to_yaml_value(&expr.right)),
                },
                value: match expr.right {
                    dsl::Operand::Number(_) => Some(operand_to_yaml_value(&expr.right)),
                    _ => None,
                },
                output: None,
                compare_output: None,
                series_target: None,
                series_timeframe: None,
                candle_reference: None,
                candle_offset_bars: None,
                action: None,
                sizing_basis: None,
                sizing_value: None,
                ..Default::default()
            })
            .collect(),
    }
}

fn operand_to_string(operand: &dsl::Operand) -> String {
    match operand {
        dsl::Operand::Number(number) => number.to_string(),
        dsl::Operand::Var(name) => name.clone(),
        dsl::Operand::Indicator { name, params } => {
            let rendered = params
                .iter()
                .map(|value| {
                    let mut text = value.to_string();
                    if text.ends_with(".0") {
                        text.truncate(text.len().saturating_sub(2));
                    }
                    text
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{name}({rendered})")
        }
    }
}

fn operand_to_yaml_value(operand: &dsl::Operand) -> serde_yaml::Value {
    match operand {
        dsl::Operand::Number(number) => {
            serde_yaml::to_value(number).unwrap_or(serde_yaml::Value::Null)
        }
        _ => serde_yaml::Value::String(operand_to_string(operand)),
    }
}

fn relop_to_string(op: &dsl::RelOp) -> &'static str {
    match op {
        dsl::RelOp::Gt => "greater_than",
        dsl::RelOp::Lt => "less_than",
        dsl::RelOp::Ge => "greater_equal",
        dsl::RelOp::Le => "less_equal",
        dsl::RelOp::Eq => "equals",
        dsl::RelOp::Ne => "not_equal",
        dsl::RelOp::CrossAbove => "cross_above",
        dsl::RelOp::CrossBelow => "cross_below",
    }
}

fn condition_required_days(condition: &dsl::Condition, stage: &str) -> Result<usize, String> {
    let mut days = 10usize;
    for (i, expr) in condition.exprs.iter().enumerate() {
        days = days.max(operand_required_days(&expr.left, &format!("{stage}.conditions[{i}].left"))?.saturating_add(10));
        days = days.max(operand_required_days(&expr.right, &format!("{stage}.conditions[{i}].right"))?.saturating_add(10));
    }
    Ok(days)
}

fn operand_required_days(operand: &dsl::Operand, path: &str) -> Result<usize, String> {
    Ok(match operand {
        dsl::Operand::Indicator { name, params } => {
            let period = |index: usize, fallback: usize| -> usize {
                params
                    .get(index)
                    .map(|value| value.max(0.0) as usize)
                    .filter(|value| *value > 0)
                    .unwrap_or(fallback)
            };
            match name.to_ascii_lowercase().as_str() {
                "ad" | "adl" | "adx" | "adx_plus_di" | "adx_minus_di" | "adxr" | "cho" | "cmf"
                | "force" | "kvo" | "kvo_signal" | "mfi" | "natr" | "supertrend" |
                "kst" | "kst_signal" | "ppo" | "ppo_signal" | "ppo_hist"
            | "schaff" | "stochrsi" | "stochrsi_k" | "stochrsi_d"
            | "tsi" | "tsi_signal" | "ultosc" | "regression" | "regression_slope" | "regression_intercept" |
                "ao" | "bop" | "cmo" | "coppock" | "dpo"
                | "fisher" | "logr" | "trix" | "mass_index" | "chop" |
                "alma" | "dema" | "frama" | "hma" | "kama" | "lwma"
                | "t3" | "tema" | "trima" | "vidya" | "wma" | "zlema" => {
                    crate::c1_preparation::requirements::native(&name.to_ascii_lowercase(), params, 0)
                        .map(|requirement| requirement.bars as usize)
                        .map_err(|reason| crate::c1_preparation::requirements::u36_parameter_error(name, path, &reason))?
                }
                "macd" | "macd_signal" | "macd_hist" => period(1, 26).saturating_add(period(2, 9)),
                "bb_upper" | "bb_middle" | "bb_lower" | "ma" | "sma" | "ema" | "rsi" | "atr"
                | "stoch_k" | "stoch_d" | "highest" | "lowest" | "momentum" | "roc" => {
                    period(0, 20)
                }
                "atr_trailing_stop" => period(0, 14)
                    .max(period(1, 20).saturating_add(period(3, 1)))
                    .saturating_add(2),
                "highest_high"
                | "lowest_low"
                | "high_pullback_level"
                | "low_rebound_level"
                | "high_breakout_level" => period(0, 20).saturating_add(period(1, 1)),
                _ => period(0, 10),
            }
        }
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn strategy_id_rejects_path_traversal_and_accepts_legit_ids() {
        for bad in [
            "../secret", "/etc/passwd", "a/b", "a\\b", "custom:../escape", ".", "..", "", "  ",
            "custom:", "a b", "a\0b", "a:b",
        ] {
            assert!(!is_valid_strategy_id(bad), "{bad:?}");
            assert!(
                strategy_candidates_with_defaults(
                    "/tmp/data",
                    bad,
                    Path::new("/tmp/img"),
                    Path::new("/tmp/legacy")
                )
                .is_empty(),
                "{bad:?}"
            );
        }
        for good in ["sma_crossover", "custom:my_strat", "custom_x-1"] {
            assert!(is_valid_strategy_id(good), "{good:?}");
        }
        assert!(!strategy_candidates("/tmp/data", "sma_cross").is_empty());
    }

    use super::*;

    #[test]
    fn strategy_build_prefers_current_image_only_for_unedited_defaults() {
        let root = std::env::temp_dir().join(format!(
            "strategy-build-defaults-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let _cleanup = TempDir(&root);
        let disk_dir = root.join("backtester/templates");
        let image_dir = root.join("image");
        let shared_dir = root.join("shared/strategies");
        for dir in [&disk_dir, &image_dir, &shared_dir] {
            fs::create_dir_all(dir).unwrap();
        }

        let id = "fixture";
        let name = "fixture.kis.yaml";
        let disk = disk_dir.join(name);
        let image = image_dir.join(name);
        let legacy = root.join("legacy.sha256");
        let managed = disk_dir.join(".default-templates-managed.sha256");
        let old = b"version: 1";
        let new = b"version: 2";
        let row = format!("{:x}  {name}\n", Sha256::digest(old));

        let first_readable = |id| {
            strategy_candidates_with_defaults(root.to_str().unwrap(), id, &image_dir, &legacy)
                .into_iter()
                .find(|path| fs::read_to_string(path).is_ok())
                .unwrap()
        };

        fs::write(&image, new).unwrap();
        assert_eq!(first_readable(id), image);
        fs::write(&disk, old).unwrap();
        fs::write(&legacy, &row).unwrap();
        assert_eq!(first_readable(id), image);
        fs::remove_file(&legacy).unwrap();
        fs::write(&managed, &row).unwrap();
        assert_eq!(first_readable(id), image);
        assert_eq!(fs::read(&disk).unwrap(), old);

        // A hard-link backup can restore the exact pre-rename inode.
        let pending = managed.with_file_name(".default-templates-pending.sha256");
        let staged_base = format!(".default-templates-staged.{name}.test");
        let staged = disk_dir.join(&staged_base);
        let backup = root.join("hardlink");
        fs::hard_link(&disk, &backup).unwrap();
        let (_, old_id) = template_file_identities(&fs::metadata(&disk).unwrap());
        let installed = b"version: B";
        fs::write(&staged, installed).unwrap();
        let (new_id, _) = template_file_identities(&fs::metadata(&staged).unwrap());
        let installed_sha = format!("{:x}", Sha256::digest(installed));
        fs::write(
            &pending,
            format!("{installed_sha} {old_id} {new_id} {staged_base}  {name}\n"),
        )
        .unwrap();
        assert_eq!(first_readable(id), image);
        fs::rename(&staged, &disk).unwrap();
        assert_eq!(first_readable(id), image);
        fs::rename(&backup, &disk).unwrap();
        assert_eq!(fs::read(&disk).unwrap(), old);
        // The prepared record survives, but its source disappeared in rename.
        assert!(!staged.exists());
        assert_eq!(first_readable(id), disk);
        fs::hard_link(&disk, &backup).unwrap();
        assert_eq!(
            template_file_identities(&fs::metadata(&disk).unwrap()).1,
            old_id
        );
        assert_eq!(first_readable(id), disk);

        fs::write(
            &pending,
            format!("{installed_sha} INSTALLED {new_id} NONE  {name}\n"),
        )
        .unwrap();
        assert_eq!(first_readable(id), disk);
        fs::remove_file(&backup).unwrap();
        assert_eq!(first_readable(id), disk);
        fs::write(&disk, b"version: D").unwrap();
        assert_eq!(first_readable(id), disk);

        // A reseed can supersede a deleted override, even across an image
        // which temporarily omits this template.
        fs::write(&managed, format!("USER_MODIFIED  {name}\n")).unwrap();
        fs::remove_file(&disk).unwrap();
        let reseeded = b"version: C";
        fs::write(&staged, reseeded).unwrap();
        let (new_id, _) = template_file_identities(&fs::metadata(&staged).unwrap());
        let reseeded_sha = format!("{:x}", Sha256::digest(reseeded));
        fs::write(
            &pending,
            format!("{reseeded_sha} NONE {new_id} {staged_base}  {name}\n"),
        )
        .unwrap();
        fs::rename(&staged, &disk).unwrap();
        assert_eq!(first_readable(id), image);
        fs::remove_file(&image).unwrap();
        assert_eq!(first_readable(id), disk);
        fs::write(&managed, format!("{reseeded_sha}  {name}\n")).unwrap();
        fs::remove_file(&pending).unwrap();
        fs::write(&image, new).unwrap();
        assert_eq!(first_readable(id), image);

        fs::write(&managed, &row).unwrap();
        // A was managed, B matches a subsequent image, and C must leave B in place.
        let edited = b"version: !";
        fs::write(&disk, edited).unwrap();
        fs::write(&image, edited).unwrap();
        assert_eq!(first_readable(id), disk);
        fs::write(&managed, format!("USER_MODIFIED  {name}\n")).unwrap();
        fs::write(&legacy, format!("{:x}  {name}\n", Sha256::digest(edited))).unwrap();
        fs::write(&image, new).unwrap();
        assert_eq!(first_readable(id), disk);
        assert_eq!(fs::read(&disk).unwrap(), edited);

        // The same legacy bytes are a user restoration after C was managed.
        fs::write(&managed, format!("{:x}  {name}\n", Sha256::digest(new))).unwrap();
        fs::write(&legacy, &row).unwrap();
        fs::write(&disk, old).unwrap();
        assert_eq!(first_readable(id), disk);
        fs::write(&managed, format!("USER_MODIFIED  {name}\n")).unwrap();
        assert_eq!(first_readable(id), disk);
        fs::remove_file(&image).unwrap();
        assert_eq!(first_readable(id), disk);

        fs::write(&image, new).unwrap();
        let shared = shared_dir.join(name);
        fs::write(&shared, b"version: saved").unwrap();
        assert_eq!(first_readable(id), shared);

        let shared_alias = shared_dir.join("custom_fixture.kis.yaml");
        fs::write(&shared_alias, b"version: saved alias").unwrap();
        fs::write(image_dir.join("custom:fixture.kis.yaml"), new).unwrap();
        assert_eq!(first_readable("custom:fixture"), shared_alias);
    }

    struct TempDir<'a>(&'a Path);

    impl Drop for TempDir<'_> {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0);
        }
    }
}
