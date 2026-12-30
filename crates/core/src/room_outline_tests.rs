//! Dividing and uniting rooms by phase (`room_outline.rs`): a floor, a ceiling or a wall
//! stays one element, and the boundary that moves by phase is an outline snapshot beside
//! its composition snapshot. Drawing a wall in a later phase divides it there by itself;
//! demolishing, deleting or moving the wall follows the frontier.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Element;

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
}

fn near(v: &Value, want: f64) {
    let got = v.as_f64().unwrap_or_else(|| panic!("{v} is not a number"));
    assert!((got - want).abs() < 0.011, "{got} isn't {want}");
}

/// The wood build-up the one slab starts with, and the ceramic one region is given.
fn wood() -> Value {
    json!([
        {"function": "finish", "material": "Wood", "thickness": 15},
        {"function": "structure", "material": "Concrete", "thickness": 185},
    ])
}

fn ceramic() -> Value {
    json!([
        {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        {"function": "structure", "material": "Concrete", "thickness": 190},
    ])
}

/// An 8 x 6 m box of existing walls, one existing floor over the whole of it in wood, and
/// two rooms placed in the one space: the living room and the bathroom it will become.
fn slab(s: &mut Session) -> (u64, u64, u64) {
    run(s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(s, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]})));
    run(s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let living = id(&run(s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    (floor, living, bath)
}

/// The partition wall drawn in New Construction across the slab, and its id.
fn partition(s: &mut Session) -> u64 {
    run(s, "phase", json!({"now": "New Construction"}));
    id(&run(s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})))
}

fn outline(s: &mut Session, element: u64, phase: &str) -> Value {
    run(s, "room_outline", json!({"id": element, "phase": phase}))
}

fn regions(s: &mut Session, element: u64, phase: &str) -> Vec<Value> {
    outline(s, element, phase)["regions"].as_array().cloned().unwrap_or_default()
}

fn region_of(s: &mut Session, element: u64, phase: &str, room: u64) -> Value {
    regions(s, element, phase).into_iter().find(|r| r["room"] == room).unwrap_or_else(|| panic!("no region of room {room} in {phase}"))
}

#[test]
fn drawing_a_wall_in_a_later_phase_divides_the_one_slab_and_ceramic_goes_on_one_side_only() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    // No snapshot: one region, exactly as before, and reading a phase writes nothing.
    assert_eq!(outline(&mut s, floor, "Existing")["snapshot_phase"], Value::Null);
    assert!(regions(&mut s, floor, "New Construction").is_empty());

    partition(&mut s);
    // The wall alone did it: a snapshot in New Construction, the same floor id, two
    // regions at the finished faces (3850 x 5800 each), Existing still whole.
    let read = outline(&mut s, floor, "New Construction");
    assert_eq!(read["id"], floor);
    assert_eq!(read["snapshot_phase"], "New Construction");
    assert_eq!(read["regions"].as_array().unwrap().len(), 2, "{read}");
    near(&region_of(&mut s, floor, "New Construction", living)["area_m2"], 22.33);
    near(&region_of(&mut s, floor, "New Construction", bath)["area_m2"], 22.33);
    assert!(regions(&mut s, floor, "Existing").is_empty(), "the wall does not bound Existing yet");
    assert!(regions(&mut s, floor, "Demolition").is_empty());

    // Ceramic in the bathroom only, over the one slab the wood runs through.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    let bath_region = region_of(&mut s, floor, "New Construction", bath);
    assert_eq!(bath_region["layers"][0]["material"], "Ceramic tile");
    let living_region = region_of(&mut s, floor, "New Construction", living);
    assert_eq!(living_region["layers"], Value::Null, "the living room keeps the element's composition");
    assert_eq!(living_region["effective_layers"][0]["material"], "Wood");

    // The takeoff of the last phase sums the regions with their compositions, and what
    // no region covers (under the walls) with the element's: ceramic over the bathroom
    // alone, wood over the living room and under the walls.
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let row = |material: &str| {
        out["rows"].as_array().unwrap().iter().find(|r| r["material"] == material).unwrap_or_else(|| panic!("no {material}: {out}")).clone()
    };
    near(&row("Ceramic tile")["area_m2"], 22.33);
    near(&row("Wood")["area_m2"], 48.0 - 22.33);
    near(&row("Concrete")["area_m2"], 48.0);
}

#[test]
fn demolishing_the_wall_unites_the_regions_and_the_finish_is_the_designers_to_redo() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    // The partition stands from Existing, so the division there is cut explicitly and
    // the bathroom given its ceramic.
    let wall = id(&run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"})));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "regions": true}));
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Existing", "room": bath, "layers": ceramic()}));
    assert_eq!(regions(&mut s, floor, "Existing").len(), 2);
    // Demolished in Demolition, it still bounds that phase, drawn demolished; New
    // Construction is where the regions unite — one region again, with no composition
    // of its own: the system picks neither wood nor ceramic.
    run(&mut s, "renovation", json!({"status": "demolished", "ids": [wall]}));
    assert_eq!(regions(&mut s, floor, "Demolition").len(), 2);
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0]["layers"], Value::Null);
    assert_eq!(regions[0]["effective_layers"][0]["material"], "Wood");
    let _ = living;
}

#[test]
fn deleting_the_wall_follows_the_frontier_back_to_one_region() {
    let mut s = Session::new();
    let (floor, _, bath) = slab(&mut s);
    let wall = partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    run(&mut s, "delete", json!({"ids": [wall]}));
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0]["layers"], Value::Null, "united, the finish is redone by the designer");
}

#[test]
fn moving_the_wall_moves_the_frontier_and_each_room_keeps_its_composition() {
    let mut s = Session::new();
    let (floor, living, bath) = slab(&mut s);
    let wall = partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    run(&mut s, "move", json!({"ids": [wall], "by": [1000, 0]}));
    // The bathroom shrinks by a metre of width and keeps its ceramic; the living room
    // grows and keeps the element's wood.
    let bath_region = region_of(&mut s, floor, "New Construction", bath);
    near(&bath_region["area_m2"], 16.53);
    assert_eq!(bath_region["layers"][0]["material"], "Ceramic tile");
    let living_region = region_of(&mut s, floor, "New Construction", living);
    near(&living_region["area_m2"], 28.13);
    assert_eq!(living_region["layers"], Value::Null);
}

#[test]
fn the_rest_outside_every_room_is_a_region_to_design() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 6000], [0, 6000]]})));
    run(&mut s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": wood()}));
    let room = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    partition(&mut s);
    let regions = regions(&mut s, floor, "New Construction");
    assert!(regions.iter().any(|r| r["room"] == room), "{regions:?}");
    assert!(regions.iter().any(|r| r["room"].is_null()), "the terrace outside is the rest: {regions:?}");
    // The rest takes a composition of its own like any room.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": null, "layers": ceramic()}));
    let rest: Vec<Value> = regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["room"].is_null()).collect();
    assert!(rest.iter().all(|r| r["layers"][0]["material"] == "Ceramic tile"), "{rest:?}");
}

#[test]
fn a_basement_cut_into_four_rooms_is_four_regions_of_the_one_slab() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "closed": true}));
    let floor = id(&run(&mut s, "floor", json!({"boundary": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]]})));
    let mut rooms = Vec::new();
    for (point, name) in [([2500, 2000], "Office"), ([7500, 2000], "Studio"), ([2500, 6000], "Laundry"), ([7500, 6000], "Store")] {
        rooms.push(id(&run(&mut s, "room", json!({"point": point, "name": name}))));
    }
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(&mut s, "wall", json!({"points": [[5000, 0], [5000, 8000]], "type": "Interior - 100mm"}));
    run(&mut s, "wall", json!({"points": [[0, 4000], [10000, 4000]], "type": "Interior - 100mm"}));
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 4, "{regions:?}");
    for room in rooms {
        near(&region_of(&mut s, floor, "New Construction", room)["area_m2"], 18.67);
    }
}

#[test]
fn a_ceiling_is_divided_by_the_same_wall() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let ceiling = id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2600})));
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    assert_eq!(regions(&mut s, ceiling, "New Construction").len(), 2);
    run(
        &mut s,
        "room_outline",
        json!({"id": ceiling, "phase": "New Construction", "room": bath, "layers": [
            {"function": "structure", "material": "Concrete", "thickness": 100},
            {"function": "finish", "material": "Ceramic tile", "thickness": 10},
        ]}),
    );
    assert_eq!(region_of(&mut s, ceiling, "New Construction", bath)["layers"][1]["material"], "Ceramic tile");
    assert_eq!(region_of(&mut s, ceiling, "New Construction", living)["layers"], Value::Null);
}

#[test]
fn a_wall_is_cut_into_stretches_along_its_line() {
    let mut s = Session::new();
    // One long existing wall, rooms on its interior side placed before the partition.
    let walls = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let south = walls["ids"][0].as_u64().unwrap();
    let living = id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    let bath = id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    let regions = regions(&mut s, south, "New Construction");
    assert_eq!(regions.len(), 2, "{regions:?}");
    assert_eq!(region_of(&mut s, south, "New Construction", living)["span"], json!([0.0, 4000.0]));
    assert_eq!(region_of(&mut s, south, "New Construction", bath)["span"], json!([4000.0, 8000.0]));
    // A stretch takes its own build-up, held to the wall's structure rules.
    let layers = run(&mut s, "wall_composition", json!({"id": south, "phase": "New Construction"}))["layers"].clone();
    run(&mut s, "room_outline", json!({"id": south, "phase": "New Construction", "room": bath, "layers": layers}));
    assert!(region_of(&mut s, south, "New Construction", bath)["layers"].is_array());
    // And the takeoff counts the stretches: the wall's net area between them, no more.
    let out = run(&mut s, "takeoff", json!({"categories": ["wall"]}));
    assert!(out["rows"].as_array().is_some_and(|rows| !rows.is_empty()), "{out}");
}

#[test]
fn configuring_before_or_after_the_wall_arrives_at_the_same_division() {
    // The explicit cut first, in the phase the wall will be drawn in: no wall yet, one
    // region; the wall then divides it and the composition set beforehand is kept.
    let mut s = Session::new();
    let (floor, _, bath) = slab(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "regions": true}));
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 1);
    partition(&mut s);
    assert_eq!(regions(&mut s, floor, "New Construction").len(), 2);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    let first = outline(&mut s, floor, "New Construction");

    // The wall first, the composition after: the same division.
    let mut t = Session::new();
    let (floor, _, bath) = slab(&mut t);
    partition(&mut t);
    run(&mut t, "room_outline", json!({"id": floor, "phase": "New Construction", "room": bath, "layers": ceramic()}));
    let second = outline(&mut t, floor, "New Construction");
    assert_eq!(first["regions"], second["regions"]);

    // A phase merely looked at writes nothing, in either order.
    let history = outline(&mut t, floor, "Existing")["history"].clone();
    outline(&mut t, floor, "Demolition");
    assert_eq!(outline(&mut t, floor, "Existing")["history"], history);
}

#[test]
fn a_snapshot_is_inherited_forward_and_follows_a_phase_renamed() {
    let mut s = Session::new();
    let (floor, _, bath) = slab(&mut s);
    partition(&mut s);
    run(&mut s, "phase", json!({"name": "Furniture"}));
    // Inherited into the phase after, with no snapshot written there.
    let read = outline(&mut s, floor, "Furniture");
    assert_eq!(read["snapshot_phase"], "New Construction");
    assert_eq!(read["regions"].as_array().unwrap().len(), 2);
    // Editing the region there writes that phase's snapshot, keeping the earlier one.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "Furniture", "room": bath, "layers": ceramic()}));
    assert_eq!(outline(&mut s, floor, "Furniture")["snapshot_phase"], "Furniture");
    assert_eq!(outline(&mut s, floor, "New Construction")["snapshot_phase"], "New Construction");
    assert_eq!(region_of(&mut s, floor, "New Construction", bath)["layers"], Value::Null);
    // Renaming the phase renames the snapshot with it.
    run(&mut s, "phase", json!({"name": "Furniture", "rename": "Fit-out"}));
    assert_eq!(outline(&mut s, floor, "Fit-out")["snapshot_phase"], "Fit-out");
    // And the phase is held against deleting while a snapshot stands in it.
    let e = s.execute("phase", &json!({"name": "Fit-out", "delete": true})).unwrap_err();
    assert!(e.contains("in use"), "{e}");
}

#[test]
fn what_may_not_be_cut_is_refused_by_name_and_a_wall_across_it_simply_does_not_activate() {
    // A sloped floor.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 2, "arrow": [[0, 0], [8000, 0]]}),
    ));
    id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    let e = s.execute("room_outline", &json!({"id": floor, "phase": "New Construction", "regions": true})).unwrap_err();
    assert!(e.contains("sloped floor"), "{e}");
    // Drawing the wall still works; it just does not activate the floor.
    partition(&mut s);
    assert!(regions(&mut s, floor, "New Construction").is_empty());

    // A sloped ceiling.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let ceiling =
        id(&run(&mut s, "ceiling", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "offset": 2600, "slopes": 30})));
    let e = s.execute("room_outline", &json!({"id": ceiling, "phase": "New Construction", "regions": true})).unwrap_err();
    assert!(e.contains("sloped ceiling"), "{e}");

    // An opening crossing the frontier.
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let floor = id(&run(
        &mut s,
        "floor",
        json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]],
               "openings": [[[3500, 2500], [4500, 2500], [4500, 3500], [3500, 3500]]]}),
    ));
    id(&run(&mut s, "room", json!({"point": [2000, 3000], "name": "Living"})));
    id(&run(&mut s, "room", json!({"point": [6000, 3000], "name": "Bath"})));
    partition(&mut s);
    assert!(regions(&mut s, floor, "New Construction").is_empty(), "the opening astride the frontier stops activation");
    let e = s.execute("room_outline", &json!({"id": floor, "phase": "New Construction", "regions": true})).unwrap_err();
    assert!(e.contains("opening") && e.contains("crosses a room boundary"), "{e}");
}

#[test]
fn without_a_snapshot_the_element_is_exactly_as_it_was() {
    let mut s = Session::new();
    let (floor, _, _) = slab(&mut s);
    // A wall of the same phase as the floor divides the rooms but writes no snapshot:
    // the division was always there.
    run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 6000]], "type": "Interior - 100mm"}));
    assert!(regions(&mut s, floor, "Existing").is_empty());
    assert!(regions(&mut s, floor, "New Construction").is_empty());
    let Some(Element::Floor(f)) = s.model.elements.get(floor) else { panic!("the floor") };
    assert!(f.outlines.is_empty());
    // The takeoff counts the whole slab in wood, as it always did.
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let wood = out["rows"].as_array().unwrap().iter().find(|r| r["material"] == "Wood").unwrap();
    near(&wood["area_m2"], 48.0);
}

#[test]
fn clearing_removes_that_phases_snapshot_and_no_other() {
    let mut s = Session::new();
    let (floor, _, _) = slab(&mut s);
    partition(&mut s);
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "clear": true}));
    assert!(regions(&mut s, floor, "New Construction").is_empty());
    let e = s.execute("room_outline", &json!({"id": floor, "phase": "New Construction", "clear": true})).unwrap_err();
    assert!(e.contains("no outline snapshot"), "{e}");
}

fn grass() -> Value {
    json!([
        {"function": "finish", "material": "Grass", "thickness": 100},
        {"function": "structure", "material": "Concrete", "thickness": 100},
    ])
}

/// One yard slab, grass in Existing, no wall and no room anywhere near it.
fn yard(s: &mut Session) -> u64 {
    run(s, "material", json!({"name": "Grass"}));
    let floor = id(&run(s, "floor", json!({"boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]]})));
    run(s, "floor_composition", json!({"id": floor, "phase": "Existing", "layers": grass()}));
    floor
}

fn drawn_region(s: &mut Session, element: u64, phase: &str, name: &str) -> Value {
    regions(s, element, phase).into_iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("no drawn region {name} in {phase}"))
}

#[test]
fn a_drawn_boundary_gives_the_barbecue_ceramic_and_the_rest_of_the_yard_grass() {
    let mut s = Session::new();
    let floor = yard(&mut s);
    // Existing: one finish over the whole yard, no snapshot.
    assert!(regions(&mut s, floor, "Existing").is_empty());
    // New Construction: a boundary drawn inside the one slab, no wall, no room.
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(
        &mut s,
        "room_outline",
        json!({"id": floor, "phase": "New Construction",
               "drawn": {"name": "Barbecue", "boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]},
               "layers": ceramic()}),
    );
    let barbecue = drawn_region(&mut s, floor, "New Construction", "Barbecue");
    near(&barbecue["area_m2"], 12.0);
    assert_eq!(barbecue["layers"][0]["material"], "Ceramic tile");
    assert_eq!(barbecue["room"], Value::Null);
    let rest: Vec<Value> = regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["name"].is_null()).collect();
    assert_eq!(rest.len(), 1, "{rest:?}");
    near(&rest[0]["area_m2"], 84.0);
    assert_eq!(rest[0]["layers"], Value::Null, "the rest is a region to design, standing with the element's grass");
    assert_eq!(rest[0]["effective_layers"][0]["material"], "Grass");
    // Existing is untouched, and the takeoff of the last phase counts both finishes.
    assert!(regions(&mut s, floor, "Existing").is_empty());
    let out = run(&mut s, "takeoff", json!({"categories": ["floor"]}));
    let row = |material: &str| {
        out["rows"].as_array().unwrap().iter().find(|r| r["material"] == material).unwrap_or_else(|| panic!("no {material}: {out}")).clone()
    };
    near(&row("Ceramic tile")["area_m2"], 12.0);
    near(&row("Grass")["area_m2"], 84.0);

    // Redrawing the boundary smaller keeps the ceramic by the region's name.
    run(
        &mut s,
        "room_outline",
        json!({"id": floor, "phase": "New Construction",
               "drawn": {"name": "Barbecue", "boundary": [[0, 0], [3000, 0], [3000, 3000], [0, 3000]]}}),
    );
    let barbecue = drawn_region(&mut s, floor, "New Construction", "Barbecue");
    near(&barbecue["area_m2"], 9.0);
    assert_eq!(barbecue["layers"][0]["material"], "Ceramic tile");
    // And its build-up is edited by name, as a room's region is by its room.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "region": "Barbecue", "layers": wood()}));
    assert_eq!(drawn_region(&mut s, floor, "New Construction", "Barbecue")["layers"][0]["material"], "Wood");
}

#[test]
fn a_drawn_region_survives_a_wall_drawn_and_deleted_across_the_yard() {
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(
        &mut s,
        "room_outline",
        json!({"id": floor, "phase": "New Construction",
               "drawn": {"name": "Barbecue", "boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]},
               "layers": ceramic()}),
    );
    // A wall across the yard recuts the slab; the drawn boundary is stored in the
    // snapshot, so the barbecue stands through it with its ceramic.
    let wall = id(&run(&mut s, "wall", json!({"points": [[6000, 0], [6000, 8000]], "type": "Interior - 100mm"})));
    let barbecue = drawn_region(&mut s, floor, "New Construction", "Barbecue");
    near(&barbecue["area_m2"], 12.0);
    assert_eq!(barbecue["layers"][0]["material"], "Ceramic tile");
    // Deleting the wall unites the rest again; the barbecue is still its own region.
    run(&mut s, "delete", json!({"ids": [wall]}));
    let barbecue = drawn_region(&mut s, floor, "New Construction", "Barbecue");
    near(&barbecue["area_m2"], 12.0);
    assert_eq!(barbecue["layers"][0]["material"], "Ceramic tile");
    let rest: Vec<Value> = regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["name"].is_null()).collect();
    assert_eq!(rest.len(), 1, "{rest:?}");
    near(&rest[0]["area_m2"], 84.0);
    // Letting the drawn region go gives its ground back to the rest, finish to redo.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "drawn": {"name": "Barbecue", "clear": true}}));
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0]["layers"], Value::Null);
}

#[test]
fn a_room_separator_in_a_later_phase_cuts_the_yard_with_no_room_closed() {
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(&mut s, "phase", json!({"now": "New Construction"}));
    run(&mut s, "room_separator", json!({"points": [[4000, 0], [4000, 8000]]}));
    // Drawing the separator alone divided the slab there; both sides are rest to design.
    let regions = regions(&mut s, floor, "New Construction");
    assert_eq!(regions.len(), 2, "{regions:?}");
    assert!(regions.iter().all(|r| r["room"].is_null() && r["name"].is_null()));
    // Naming one side by a drawn boundary along the separator gives it its finish, and
    // the other side keeps the grass.
    run(
        &mut s,
        "room_outline",
        json!({"id": floor, "phase": "New Construction",
               "drawn": {"name": "Barbecue", "boundary": [[0, 0], [4000, 0], [4000, 8000], [0, 8000]]},
               "layers": ceramic()}),
    );
    near(&drawn_region(&mut s, floor, "New Construction", "Barbecue")["area_m2"], 32.0);
    let rest: Vec<Value> = regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["name"].is_null()).collect();
    assert_eq!(rest.len(), 1, "{rest:?}");
    near(&rest[0]["area_m2"], 64.0);
    assert_eq!(rest[0]["effective_layers"][0]["material"], "Grass");
}

#[test]
fn drawing_the_finish_region_before_or_after_the_phase_arrives_at_the_same_division() {
    // Configured for New Construction while still standing in Existing.
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(
        &mut s,
        "room_outline",
        json!({"id": floor, "phase": "New Construction",
               "drawn": {"name": "Barbecue", "boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]},
               "layers": ceramic()}),
    );
    let first = outline(&mut s, floor, "New Construction");
    assert!(regions(&mut s, floor, "Existing").is_empty());
    // The same, done after moving to New Construction.
    let mut t = Session::new();
    let floor = yard(&mut t);
    run(&mut t, "phase", json!({"now": "New Construction"}));
    run(
        &mut t,
        "room_outline",
        json!({"id": floor, "phase": "New Construction",
               "drawn": {"name": "Barbecue", "boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]},
               "layers": ceramic()}),
    );
    assert_eq!(first["regions"], outline(&mut t, floor, "New Construction")["regions"]);
}

#[test]
fn several_drawn_finish_regions_share_the_one_yard_slab() {
    // The real case: a barbecue area and two grassed areas on the one yard floor, no
    // wall separating any of them. The two grass regions carry the same composition
    // without being the same region.
    let mut s = Session::new();
    let floor = yard(&mut s);
    run(&mut s, "phase", json!({"now": "New Construction"}));
    for (name, boundary, layers) in [
        ("Barbecue", json!([[0, 0], [4000, 0], [4000, 3000], [0, 3000]]), ceramic()),
        ("Grass north", json!([[0, 4000], [5000, 4000], [5000, 8000], [0, 8000]]), grass()),
        ("Grass east", json!([[7000, 0], [12000, 0], [12000, 5000], [7000, 5000]]), grass()),
    ] {
        run(
            &mut s,
            "room_outline",
            json!({"id": floor, "phase": "New Construction", "drawn": {"name": name, "boundary": boundary}, "layers": layers}),
        );
    }
    assert!(regions(&mut s, floor, "Existing").is_empty(), "Existing is still the one grass finish");
    let barbecue = drawn_region(&mut s, floor, "New Construction", "Barbecue");
    near(&barbecue["area_m2"], 12.0);
    assert_eq!(barbecue["layers"][0]["material"], "Ceramic tile");
    let north = drawn_region(&mut s, floor, "New Construction", "Grass north");
    let east = drawn_region(&mut s, floor, "New Construction", "Grass east");
    near(&north["area_m2"], 20.0);
    near(&east["area_m2"], 25.0);
    assert_eq!(north["layers"], east["layers"], "the same composition, two regions");
    // What no drawn boundary holds is the rest, a region to design like the others.
    let rest: Vec<Value> = regions(&mut s, floor, "New Construction").into_iter().filter(|r| r["name"].is_null()).collect();
    assert!(!rest.is_empty(), "the ground between them is the rest");
    let rest_area: f64 = rest.iter().map(|r| r["area_m2"].as_f64().unwrap()).sum();
    assert!((rest_area - 39.0).abs() < 0.011, "rest {rest_area} isn't 39");
    // Editing one grass region leaves the other grass.
    run(&mut s, "room_outline", json!({"id": floor, "phase": "New Construction", "region": "Grass east", "layers": wood()}));
    assert_eq!(drawn_region(&mut s, floor, "New Construction", "Grass east")["layers"][0]["material"], "Wood");
    assert_eq!(drawn_region(&mut s, floor, "New Construction", "Grass north")["layers"][0]["material"], "Grass");
    // A wall drawn across the yard afterwards recuts around all three drawn regions.
    let wall = id(&run(&mut s, "wall", json!({"points": [[6000, 0], [6000, 8000]], "type": "Interior - 100mm"})));
    for (name, area) in [("Barbecue", 12.0), ("Grass north", 20.0), ("Grass east", 25.0)] {
        near(&drawn_region(&mut s, floor, "New Construction", name)["area_m2"], area);
    }
    run(&mut s, "delete", json!({"ids": [wall]}));
    for (name, area) in [("Barbecue", 12.0), ("Grass north", 20.0), ("Grass east", 25.0)] {
        near(&drawn_region(&mut s, floor, "New Construction", name)["area_m2"], area);
    }
    assert_eq!(drawn_region(&mut s, floor, "New Construction", "Barbecue")["layers"][0]["material"], "Ceramic tile");
}
