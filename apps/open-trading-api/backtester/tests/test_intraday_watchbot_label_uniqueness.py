from collections import defaultdict
from kis_mcp_strategy_presets_support import list_strategy_runtime_presets


def test_dynamic_runtime_strategy_labels_are_unique() -> None:
    label_to_ids: dict[str, list[str]] = defaultdict(list)

    catalog = list_strategy_runtime_presets()
    assert catalog
    for item in catalog:
        template_id = str(item["id"])
        label = str(item.get("name") or "").strip()
        assert label, f"runtime catalog strategy missing label: {template_id}"
        label_to_ids[label].append(template_id)

    duplicates = {
        label: sorted(template_ids)
        for label, template_ids in sorted(label_to_ids.items())
        if len(template_ids) > 1
    }

    assert not duplicates, "\n".join(
        f"{label} -> {template_ids}" for label, template_ids in duplicates.items()
    )
