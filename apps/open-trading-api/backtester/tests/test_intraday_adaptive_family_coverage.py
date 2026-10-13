from pathlib import Path


TEMPLATES_DIR = Path(__file__).resolve().parents[1] / "templates_experimental"


def _template_ids() -> set[str]:
    return {path.name.removesuffix('.kis.yaml') for path in TEMPLATES_DIR.glob('*.kis.yaml')}


def _is_adaptive_root(template_id: str) -> bool:
    return (
        '_adaptive_exit_regime_' in template_id
        or '_adaptive_exit_' in template_id
        or '_adaptive_reclaim_' in template_id
    )


def _expected_adaptive_variants(template_id: str) -> tuple[str, str]:
    if '_adaptive_exit_regime_' in template_id:
        return (
            template_id.replace('_adaptive_exit_regime_', '_adaptive_supercycle_trail_', 1),
            template_id.replace('_adaptive_exit_regime_', '_adaptive_psar_supercycle_', 1),
        )
    if '_adaptive_exit_' in template_id:
        return (
            template_id.replace('_adaptive_exit_', '_adaptive_supercycle_trail_', 1),
            template_id.replace('_adaptive_exit_', '_adaptive_psar_supercycle_', 1),
        )
    if '_adaptive_reclaim_' in template_id:
        return (
            template_id.replace('_adaptive_reclaim_', '_adaptive_supercycle_reclaim_', 1),
            template_id.replace('_adaptive_reclaim_', '_adaptive_psar_supercycle_reclaim_', 1),
        )
    raise ValueError(f'unsupported adaptive root template: {template_id}')


def test_intraday_adaptive_families_have_supercycle_and_psar_variants() -> None:
    template_ids = _template_ids()
    missing: list[str] = []

    for template_id in sorted(template_ids):
        if not _is_adaptive_root(template_id):
            continue
        expected_supercycle, expected_psar = _expected_adaptive_variants(template_id)
        if expected_supercycle not in template_ids:
            missing.append(f'{template_id} -> missing {expected_supercycle}')
        if expected_psar not in template_ids:
            missing.append(f'{template_id} -> missing {expected_psar}')

    assert not missing, '\n'.join(missing)
