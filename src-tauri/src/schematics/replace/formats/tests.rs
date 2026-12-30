use super::*;
use crate::schematics::{
    read_nbt,
    replace::{Action, Registry, Rule, catalog, replace},
};
use fastnbt::nbt;
use flate2::{Compression, write::GzEncoder};
use std::{fs, io::Write, path::Path};

fn rule(source: &str, target: &str) -> Rule {
    Rule {
        source: source.into(),
        target: target.into(),
        filter: Default::default(),
        overrides: Default::default(),
        inherit: true,
    }
}

#[test]
fn registry_includes_plain_blocks_and_valid_defaults_in_every_release() {
    for (version, name, _) in &super::super::DEFINITIONS.versions {
        let registry = Registry::new(Some(*version));
        assert_eq!(registry.version, name);
        for id in ["air", "stone", "dirt", "oak_planks"] {
            let mut change = rule("oak_stairs", id);
            change.validate(&registry).unwrap();
            assert!(registry.schema(&change.target).unwrap().0.is_empty());
        }
        for &index in registry.blocks.values() {
            let (values, defaults) = &registry.schemas[index];
            assert_eq!(values.len(), defaults.len());
            for (key, value) in defaults {
                assert!(values[key].contains(value));
            }
        }
    }
}

#[test]
fn replacement_respects_filter_domain_defaults_and_overrides() {
    let registry = Registry::new(Some(4903));
    assert_eq!(registry.version, "26.2");
    assert!(!registry.fallback);
    let old = sponge_state("oak_stairs[facing=east,half=top,waterlogged=true]").unwrap();
    let mut r = rule("oak_stairs", "spruce_stairs");
    r.filter.insert("half".into(), "bottom".into());
    r.overrides.insert("facing".into(), "west".into());
    r.validate(&registry).unwrap();
    assert_eq!(r.apply(&old, &registry), None);
    r.filter.insert("half".into(), "top".into());
    assert_eq!(
        r.apply(&old, &registry).unwrap(),
        sponge_state("spruce_stairs[facing=west,half=top,shape=straight,waterlogged=true]")
            .unwrap()
    );
    r.inherit = false;
    assert_eq!(
        r.apply(&old, &registry).unwrap().properties["half"],
        "bottom"
    );
    r.target = "stone".into();
    assert!(r.validate(&registry).is_err());
    r.overrides.clear();
    r.validate(&registry).unwrap();
    assert!(r.apply(&old, &registry).unwrap().properties.is_empty());
    r.target = "mod:unknown".into();
    r.validate(&registry).unwrap();
    assert!(
        !Registry::new(Some(2586))
            .blocks
            .contains_key("minecraft:cherry_stairs")
    );
}

#[test]
fn preview_copy_and_overwrite_multiregion_litematic() {
    let dir = tempfile::tempdir().unwrap();
    let instance = dir.path();
    fs::create_dir(instance.join("schematics")).unwrap();
    let path = Path::new("schematics/source.litematic");
    let data = nbt!({
        "MinecraftDataVersion":4903,"Version":7,
        "Metadata":{"Author":"测试","TotalBlocks":4,"PreviewImageData":[I;1,2]},
        "Regions":{
            "one":{"Position":{"x":0,"y":0,"z":0},"Size":{"x":-2,"y":1,"z":1},
                "BlockStatePalette":[{"Name":"minecraft:air"},{"Name":"minecraft:chest"},{"Name":"minecraft:furnace"}],
                "BlockStates":[L;9],"TileEntities":[{"x":0,"y":0,"z":0,"id":"chest"},{"x":1,"y":0,"z":0,"id":"furnace"}],
                "Entities":[{"id":"minecraft:hopper_minecart","Pos":[-0.5,0.0,0.5]}],
                "PendingBlockTicks":[{"x":0,"y":0,"z":0}]},
            "two":{"Position":{"x":2,"y":0,"z":0},"Size":{"x":2,"y":1,"z":1},
                "BlockStatePalette":[{"Name":"minecraft:air"},{"Name":"minecraft:chest"}],"BlockStates":[L;5]}
        }
    });
    let bytes = fastnbt::to_bytes_with_opts(&data, SerOpts::new().root_name("Root")).unwrap();
    let mut writer = GzEncoder::new(Vec::new(), Compression::default());
    writer.write_all(&bytes).unwrap();
    let original = writer.finish().unwrap();
    fs::write(instance.join(path), &original).unwrap();
    let input = catalog(instance, path).unwrap();
    assert_eq!(
        input
            .states
            .iter()
            .find(|e| e.0.name == "minecraft:chest")
            .unwrap()
            .1,
        3
    );
    let run = |action| {
        replace(
            instance,
            path,
            &input.revision,
            rule("chest", "air"),
            action,
        )
    };
    let result = run(Action::Preview).unwrap();
    assert_eq!(
        (
            result.matched,
            result.changed,
            result.removed_entities,
            result.removed_ticks
        ),
        (3, 3, 1, 1)
    );
    assert!(result.preview.is_some(), "{:?}", result.preview_error);
    let mesh = serde_json::to_value(&result.preview).unwrap();
    assert_eq!(
        mesh["entities"][0]["position"],
        serde_json::json!([0.5, 0., 0.5])
    );
    assert_eq!(mesh["entities"].as_array().unwrap().len(), 1);
    assert!(
        run(Action::SaveAs {
            name: "../bad".into()
        })
        .is_err()
    );
    run(Action::SaveAs {
        name: "copy".into(),
    })
    .unwrap();
    assert!(
        run(Action::SaveAs {
            name: "copy".into()
        })
        .is_err()
    );
    assert_eq!(fs::read(instance.join(path)).unwrap(), original);
    let (updated, compressed) = read_nbt(&instance.join("schematics/copy.litematic")).unwrap();
    assert!(compressed && updated.starts_with(b"\x0a\x00\x04Root"));
    let tags: Compound = fastnbt::from_bytes(&updated).unwrap();
    let metadata = object(&tags["Metadata"]).unwrap();
    let regions = object(&tags["Regions"]).unwrap();
    assert_eq!(metadata["TotalBlocks"], nbt!(1));
    assert!(!metadata.contains_key("PreviewImageData"));
    assert_eq!(metadata["Author"], nbt!("测试"));
    assert_eq!(
        object(&regions["one"]).unwrap()["Entities"],
        nbt!([{"id":"minecraft:hopper_minecart","Pos":[-0.5,0.0,0.5]}])
    );
    assert_eq!(
        object(&regions["one"]).unwrap()["TileEntities"],
        nbt!([{"x":1,"y":0,"z":0,"id":"furnace"}])
    );
    assert_eq!(
        object(&regions["two"]).unwrap()["BlockStates"],
        nbt!([L; 0])
    );
    run(Action::Overwrite).unwrap();
    assert!(run(Action::Overwrite).is_err());
}

#[test]
fn changing_only_facing_keeps_inventory_and_modern_states() {
    let data = nbt!({
        "size":[2,1,1],
        "palette":[{"":"minecraft:stone"},{"id":"minecraft:furnace","properties":{"facing":"west","lit":"true"}}],
        "blocks":[
            {"pos":[0,0,0],"state":0},
            {"pos":[1,0,0],"state":1,"nbt":{"id":"minecraft:furnace","Items":[{"id":"minecraft:iron_ore","count":7}]}}
        ]
    });
    let registry = Registry::new(Some(4903));
    let mut rule = rule("furnace", "furnace");
    rule.validate(&registry).unwrap();
    let original = fastnbt::to_bytes(&data).unwrap();
    let mut edit = Edit::new(&registry, Some(&rule));
    assert!(process(&original, "nbt", &mut edit).unwrap().is_empty());
    assert_eq!((edit.info.matched, edit.info.changed), (1, 0));

    rule.overrides.insert("facing".into(), "east".into());
    let mut edit = Edit::new(&registry, Some(&rule));
    let bytes = process(&original, "nbt", &mut edit).unwrap();
    assert_eq!((edit.info.changed, edit.info.removed_entities), (1, 0));
    let updated: Compound = fastnbt::from_bytes(&bytes).unwrap();
    assert_eq!(updated["blocks"], object(&data).unwrap()["blocks"]);
    assert_eq!(
        updated["palette"],
        nbt!([
            {"":"minecraft:stone"},
            {"id":"minecraft:furnace","properties":{"facing":"east","lit":"true"}}
        ])
    );
}

#[test]
fn rejects_invalid_coordinates_and_ambiguous_palettes() {
    let registry = Registry::new(Some(4903));
    for data in [
        nbt!({"size":[1,1,1],"palette":["minecraft:stone"],"blocks":[{"pos":[1,0,0],"state":0}]}),
        nbt!({"size":[1,1,1],"palette":["minecraft:stone"],"blocks":[{"pos":[0,0,0],"state":1}]}),
        nbt!({"size":[1,1,1],"palettes":[["minecraft:stone"],["minecraft:air"]],"blocks":[{"pos":[0,0,0],"state":0}]}),
    ] {
        let mut edit = Edit::new(&registry, None);
        assert!(process(&fastnbt::to_bytes(&data).unwrap(), "nbt", &mut edit).is_err());
    }
}

#[test]
fn repacks_cross_word_indices() {
    for len in [2, 4, 5, 17, 33, 129, 1025] {
        let cells: Vec<_> = (0..2000).map(|n| (n % len) as u32).collect();
        let words = pack(&cells, len).unwrap();
        assert!(
            packed_indices(&words, cells.len(), len)
                .unwrap()
                .map(|i| i as u32)
                .eq(cells)
        );
    }
}

#[test]
fn sponge_and_structure_keep_other_data_and_merge_identical_states() {
    let registry = Registry::new(Some(4903));
    let mut r = rule("chest", "stone");
    r.validate(&registry).unwrap();
    for (ext, data) in [
        (
            "schem",
            nbt!({"Schematic":{"Width":2i16,"Length":1i16,"Height":1i16,
            "Blocks":{"Palette":{"minecraft:chest":130,"minecraft:stone":1},"Data":[B;-126,1,1],
            "BlockEntities":[{"Pos":[I;0,0,0]}]}}}),
        ),
        (
            "schem",
            nbt!({"Width":2i16,"Length":1i16,"Height":1i16,
            "Palette":{"minecraft:chest":0,"minecraft:stone":1},"PaletteMax":2,"BlockData":[B;0,1],
            "BlockEntities":[{"Pos":[I;0,0,0]}]}),
        ),
        (
            "nbt",
            nbt!({"size":[2,1,1],"palette":[{"Name":"minecraft:chest"},{"Name":"minecraft:stone"}],
            "blocks":[{"pos":[0,0,0],"state":0,"nbt":{"id":"minecraft:chest"}},{"pos":[1,0,0],"state":1}]}),
        ),
    ] {
        let mut edit = Edit::new(&registry, Some(&r));
        let updated = process(&fastnbt::to_bytes(&data).unwrap(), ext, &mut edit).unwrap();
        assert_eq!((edit.info.changed, edit.info.removed_entities), (1, 1));
        let mut inventory = Edit::new(&registry, None);
        process(&updated, ext, &mut inventory).unwrap();
        assert_eq!(inventory.inventory.len(), 1);
        assert_eq!(inventory.inventory[&sponge_state("stone").unwrap()], 2);
    }
}
