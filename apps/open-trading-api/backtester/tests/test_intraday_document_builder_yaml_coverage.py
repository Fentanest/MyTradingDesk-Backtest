from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[4]
YAML_IMPORTER_TEST_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "strategy_builder"
    / "frontend"
    / "src"
    / "lib"
    / "builder"
    / "yamlImporter.test.ts"
)
YAML_SERIALIZER_TEST_PATH = (
    REPO_ROOT
    / "apps"
    / "open-trading-api"
    / "strategy_builder"
    / "frontend"
    / "src"
    / "lib"
    / "builder"
    / "yamlSerializer.test.ts"
)


# Importer preserves references; serializer literal-value coverage remains below.
DOCUMENT_122_ANCHORS = {
    "extended_risk_round_trip": {
        YAML_SERIALIZER_TEST_PATH: {
            'test("buildYamlString round-trips extended risk schema through importer", () => {',
            'assert.equal(state.risk.timeStop.forceExitAtHhmm, "15:17");',
            'assert.equal(state.risk.entryWindow.allowEntryAfterHhmm, "09:12");',
            # 계약 1.2: 적응형 청산·옛 레짐 가드 삭제 → 고점 추적 확장·수익 보호·강세장 판정·하루 매수 왕복
            '[state.risk.trailingStop, state.risk.profitProtect, state.risk.regimeGuard, state.risk.maxDailyBuysPerSymbol],',
        },
        YAML_IMPORTER_TEST_PATH: {
            'test("parseYamlToBuilderState preserves strategy param references and extended risk fields", () => {',
            'assert.equal(state.risk.timeStop.forceExitAtHhmm, "15:15");',
            'assert.equal(state.risk.entryWindow.allowEntryAfterHhmm, "09:05");',
            'assert.deepEqual(state.risk.profitProtect, { enabled: true, activationProfitPct: 5, protectProfitPct: 2 });',
            'assert.equal(state.risk.maxDailyBuysPerSymbol, 2);',
        },
    },
    "indicator_param_string_number_import_export": {
        YAML_SERIALIZER_TEST_PATH: {
            'assert.equal(yaml.strategy.indicators[0]?.params.anchor_side, "high");',
            'assert.equal(yaml.strategy.indicators[0]?.params.other_side_mode, "ratio");',
            'assert.equal(yaml.strategy.entry.conditions[0]?.compare_to, 3.5);',
            'assert.equal(yaml.strategy.exit.conditions[0]?.compare_output, "signal");',
        },
        YAML_IMPORTER_TEST_PATH: {
            'assert.equal(state.indicators[0]?.params.anchor_side, "$anchor_side");',
            'assert.equal(state.entry.conditions[0]?.right.value, "$entry_threshold");',
            'assert.equal(state.exit.conditions[0]?.left.type, "price");',
            'assert.equal(state.exit.conditions[0]?.right.type, "price");',
        },
    },
    "preset_yaml_validation": {
        YAML_IMPORTER_TEST_PATH: {
            'test("all curated preset YAML files import into BuilderState without warnings", () => {',
            'assert.ok(templateFiles.length > 0, "curated preset templates should exist");',
            'assert.deepEqual(warnings, [], `${templateName}: importer warnings should be empty`);',
            'assert.ok(state.entry.conditions.length > 0, `${templateName}: entry conditions should exist`);',
            'state.exit.conditions.length > 0 || hasRiskExit,',
        },
    },
}


def test_document_builder_yaml_coverage_anchors_exist() -> None:
    failures: list[str] = []

    for requirement, file_map in DOCUMENT_122_ANCHORS.items():
        for path, anchors in file_map.items():
            source = path.read_text(encoding="utf-8")
            for anchor in sorted(anchors):
                if anchor not in source:
                    failures.append(f"{requirement}: missing anchor in {path.name}: {anchor}")

    assert not failures, "\n".join(failures)
