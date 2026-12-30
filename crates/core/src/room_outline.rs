//! Dividing and uniting rooms by phase: a floor, a ceiling or a wall stays one element, and
//! the boundary that moves by phase is an outline snapshot beside its composition snapshot
//! ([`OutlineSnapshot`]). Drawing a wall in a later phase across an existing floor divides it
//! in that phase; demolishing or deleting the wall unites the regions again; moving the wall
//! moves the frontier and each region keeps its own composition by the room it is. The cut is
//! always at the rooms' finished faces, whatever measure the project takes room areas by. A
//! finish region needs no room closed around it: a room separator, or a boundary drawn
//! inside the one slab and named (ceramic at the barbecue, grass over the rest of the
//! yard), cuts it the same way, and the drawn boundary is stored in the snapshot so every
//! recut keeps it.
//! Without a snapshot an element is one region exactly as it always was, and a project with
//! no snapshot and no wall drawn in a later phase pays nothing here.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::engine::Session;
use crate::geom::{self, P2, Region};
use crate::ids::Changed;
use crate::model::{Element, Guid, Id, Layer, LayerStatus, Model, OutlineRegion, OutlineSnapshot, RoomArea, TOL};
use crate::phasing::{self, Status};

/// The outline snapshots element `e` carries, where it is one that can: a floor, a ceiling
/// or a wall.
pub fn outlines_of(e: &Element) -> Option<&Vec<OutlineSnapshot>> {
    match e {
        Element::Floor(f) => Some(&f.outlines),
        Element::Ceiling(c) => Some(&c.outlines),
        Element::Wall(w) => Some(&w.outlines),
        _ => None,
    }
}

fn outlines_mut(e: &mut Element) -> Option<&mut Vec<OutlineSnapshot>> {
    match e {
        Element::Floor(f) => Some(&mut f.outlines),
        Element::Ceiling(c) => Some(&mut c.outlines),
        Element::Wall(w) => Some(&mut w.outlines),
        _ => None,
    }
}

/// The outline snapshot in force for `e` in `phase` (none: the last phase), inherited
/// forward from the latest snapshot at or before it.
pub fn outline_at<'a>(m: &Model, e: &'a Element, phase: Option<&str>) -> Option<&'a OutlineSnapshot> {
    let phase = m.floor_phase(phase)?;
    OutlineSnapshot::at(outlines_of(e)?, &m.phases, phase)
}

/// The regions `e` is cut into in `phase` (none: the last phase); none, it is one region.
pub fn regions_at<'a>(m: &Model, e: &'a Element, phase: Option<&str>) -> Option<&'a [OutlineRegion]> {
    outline_at(m, e, phase).map(|s| s.regions.as_slice())
}

/// The regions of `outlines` in force in `phase` (none: the last phase).
pub fn regions_of<'a>(m: &Model, outlines: &'a [OutlineSnapshot], phase: Option<&str>) -> Option<&'a [OutlineRegion]> {
    OutlineSnapshot::at(outlines, &m.phases, m.floor_phase(phase)?).map(|s| s.regions.as_slice())
}

/// The element's own build-up in `phase`, which a region without one of its own uses.
pub fn element_layers<'a>(m: &'a Model, e: &'a Element, phase: Option<&str>) -> Cow<'a, [Layer]> {
    match e {
        Element::Floor(f) => m.floor_layers_at(f, phase),
        Element::Ceiling(c) => m.ceiling_layers_at(c, phase),
        Element::Wall(w) => m.wall_layers_at(w, phase),
        _ => Cow::Borrowed(&[]),
    }
}

/// The build-up `region` stands with in `phase`: its own where the designer gave it one,
/// else the element's composition there.
pub fn region_layers<'a>(m: &'a Model, e: &'a Element, region: &'a OutlineRegion, phase: Option<&str>) -> Cow<'a, [Layer]> {
    match &region.layers {
        Some(layers) => Cow::Borrowed(layers),
        None => element_layers(m, e, phase),
    }
}

/// What each of `region`'s layers is in `phase`, as a wall's are read
/// ([`Model::wall_layer_statuses_at`]): classified in the outline snapshot's own phase
/// against what stood in that region before it — the same room's region of the snapshot in
/// force in the phase before, else the element's build-up then. Inherited into a later
/// phase, a layer laid in the snapshot's phase stands as existing there.
pub fn region_statuses(m: &Model, e: &Element, region: &OutlineRegion, phase: Option<&str>) -> Vec<LayerStatus> {
    let layers = region_layers(m, e, region, phase);
    let Some(phase) = m.floor_phase(phase) else {
        return vec![LayerStatus::Existing; layers.len()];
    };
    let Some(snapshot) = outline_at(m, e, Some(phase)).filter(|s| s.phase == phase) else {
        return vec![LayerStatus::Existing; layers.len()];
    };
    let _ = snapshot;
    let at = m.phases.iter().position(|p| p == phase).unwrap_or(0);
    let Some(before) = at.checked_sub(1).and_then(|i| m.phases.get(i)) else {
        return vec![LayerStatus::Existing; layers.len()];
    };
    let previous: Cow<[Layer]> = match regions_at(m, e, Some(before))
        .and_then(|regions| regions.iter().find(|r| r.room == region.room && r.name == region.name && r.layers.is_some()))
    {
        Some(old) => region_layers(m, e, old, Some(before)),
        None => element_layers(m, e, Some(before)),
    };
    crate::model::classify_layers(&layers, &previous)
}

/// The region of `e` in `phase` holding plan point `p`, where it has a snapshot there.
pub fn region_holding<'a>(m: &Model, e: &'a Element, phase: Option<&str>, p: P2) -> Option<&'a OutlineRegion> {
    let regions = regions_at(m, e, phase)?;
    match e {
        Element::Wall(w) => {
            let dir = (w.end - w.start).unit();
            let t = (p - w.start).dot(dir);
            regions.iter().find(|r| r.span.is_some_and(|[from, to]| from - TOL <= t && t <= to + TOL))
        }
        _ => regions.iter().find(|r| geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| geom::contains(o, p))),
    }
}

/// The phase index an element was made in: its `Phase Created`, the first phase without one.
fn created_at(m: &Model, e: &Element) -> usize {
    phasing::value(m, e, phasing::CREATED).and_then(|n| phasing::index(m, n)).unwrap_or(0)
}

/// Why `e` may not be cut into regions, where it may not: said so it can be put right. An
/// automatic activation that meets one of these simply does not activate; the explicit
/// command refuses naming it, and nothing already standing is broken either way.
pub fn refusal(m: &Model, e: &Element) -> Option<String> {
    match e {
        Element::Floor(f) => {
            if !f.shape.is_empty() {
                return Some(
                    "a floor with a shaped top (shape points or split lines) is not cut into room regions; \
                     its falls are one surface, so give the whole floor its composition by phase instead"
                        .into(),
                );
            }
            if f.slope != 0.0 || f.arrow.is_some() {
                return Some(
                    "a sloped floor is not cut into room regions; its slope is one surface, so give the \
                     whole floor its composition by phase instead"
                        .into(),
                );
            }
            None
        }
        Element::Ceiling(c) => {
            if c.sloped() {
                return Some(
                    "a sloped ceiling is not cut into room regions; its slopes are one surface, so give \
                     the whole ceiling its composition by phase instead"
                        .into(),
                );
            }
            None
        }
        Element::Wall(w) => {
            if w.arc != 0.0 {
                return Some(
                    "a curved wall is not cut into room regions along its line; give the whole wall its composition by phase instead"
                        .into(),
                );
            }
            if m.types.wall.get(&w.type_name).is_some_and(|t| t.curtain.is_some()) {
                return Some("a curtain wall has no layer composition to version by room; it is not cut into regions".into());
            }
            None
        }
        _ => Some(format!("a {} is not cut into room regions; a floor, a ceiling or a wall is", e.category())),
    }
}

/// A room of a level as a phase has it: its identity and its boundary at the finished faces
/// of the walls standing in that phase.
struct RoomInPhase {
    guid: Guid,
    region: Region,
}

/// The rooms on `level` standing in the phase at `at`, each with its boundary at the
/// finished faces then — always the finish, whatever measure the project takes room areas
/// by, because a floor is cut where the finish face stands. Walls made in a later phase do
/// not bound it yet and walls taken down in an earlier one no longer do; a wall demolished
/// in this phase still stands in it, as it is drawn. (The rooms' own boundary in a phase,
/// [`crate::rooms::Rooms::bound_in_phase`], follows the walls' compositions then but not
/// which walls stand then, so the plan is found the same way here, of the walls standing.)
type RoomsInPhase = (Vec<RoomInPhase>, Vec<Vec<P2>>, Vec<(P2, P2)>);

fn rooms_in_phase(m: &Model, level: Guid, at: usize) -> RoomsInPhase {
    let phase = m.phases.get(at).map(String::as_str);
    let rings: Vec<(Id, Vec<P2>)> = m
        .room_rings_in_phase(level, RoomArea::Finish, None, phase)
        .into_iter()
        .filter(|(id, _)| m.elements.get(*id).is_some_and(|e| phasing::status(m, e, at).is_some()))
        .collect();
    let mut lines: Vec<(P2, P2)> = rings.iter().flat_map(|(_, ring)| geom::ring_edges(ring)).collect();
    // A room separator standing then: it bounds a room here, and it also cuts a floor or
    // a ceiling into finish regions where no room is closed on either side.
    let mut separators: Vec<(P2, P2)> = Vec::new();
    for (_, e) in &m.elements {
        if let Element::RoomSeparator(rs) = e
            && m.same(rs.level, level)
            && phasing::status(m, e, at).is_some()
        {
            lines.push((rs.start, rs.end));
            separators.push((rs.start, rs.end));
        }
    }
    for outline in m.bounding_columns(level) {
        lines.extend(geom::ring_edges(&outline));
    }
    let faces = geom::Faces::new(geom::faces(&lines, TOL));
    let mut rooms = Vec::new();
    for (id, e) in &m.elements {
        let Element::Room(r) = e else { continue };
        if !m.same(r.level, level) || phasing::status(m, e, at).is_none() {
            continue;
        }
        let region = match &r.kept {
            Some(k) => k.at(RoomArea::Finish).cloned(),
            None => {
                if rings.iter().any(|(_, ring)| geom::contains(ring, r.point)) {
                    None
                } else {
                    faces.region_in(r.point, TOL)
                }
            }
        };
        if let Some(region) = region {
            // Two rooms cannot share a space: the one placed later is redundant there, as
            // a plan has it, and the space is the first room's.
            if rooms.iter().any(|o: &RoomInPhase| crate::model::region_holds(&o.region, r.point)) {
                continue;
            }
            if let Some(guid) = m.elements.guid(*id) {
                rooms.push(RoomInPhase { guid, region });
            }
        }
    }
    (rooms, rings.into_iter().map(|(_, ring)| ring).collect(), separators)
}

/// Whether segment `a`-`b` properly crosses segment `c`-`d`: they meet at a point inside
/// both, not at an end and not along each other.
fn crosses(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
    let (s1, s2, s3, s4) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
    let eps = 1.0;
    ((s1 > eps && s2 < -eps) || (s1 < -eps && s2 > eps)) && ((s3 > eps && s4 < -eps) || (s3 < -eps && s4 > eps))
}

/// A point well inside `ring`, less its `holes`.
fn sample(ring: &[P2], holes: &[Vec<P2>]) -> Option<P2> {
    geom::inner_point(&Region { outer: ring.to_vec(), holes: holes.to_vec() }).or_else(|| {
        let c = geom::centroid(ring);
        (geom::contains(ring, c) && !holes.iter().any(|h| geom::contains(h, c))).then_some(c)
    })
}

/// The regions a floor or a ceiling is cut into in the phase at `at`, geometry only: the
/// arrangement of its outline and openings with the rooms' boundaries at their finished
/// faces. A face inside a wall standing then is under the wall and is no region; a face in
/// no room is the rest, a region of its own to design. Slivers of no area are dropped.
/// A drawn finish region carried into a recut: its name and the boundary drawn for it.
type Drawn = (String, Vec<P2>, Vec<Vec<P2>>);

fn slab_regions(m: &Model, id: Id, e: &Element, at: usize, drawn: &[Drawn]) -> Result<Vec<OutlineRegion>, String> {
    let (level, boundary, openings, z) = match e {
        Element::Floor(f) => (f.level, &f.boundary, &f.openings, m.elevation(f.level) + f.offset),
        Element::Ceiling(c) => (c.level, &c.boundary, &c.openings, m.elevation(c.level) + c.offset),
        _ => return Err(refusal(m, e).unwrap_or_else(|| "not a floor or a ceiling".into())),
    };
    let (rooms, wall_rings, separators) = rooms_in_phase(m, level, at);
    // The shafts cutting it in this phase: one wholly in a region is a hole in it, one
    // crossing a room boundary is refused, naming it.
    let mut holes: Vec<Vec<P2>> = openings.clone();
    for (shaft_id, se) in &m.elements {
        let Element::Shaft(sh) = se else { continue };
        if phasing::status(m, se, at).is_none() {
            continue;
        }
        let (bottom, top) = m.span(sh.level, sh.base_offset, sh.top_level, sh.height);
        if !(bottom - TOL <= z && z <= top + TOL) {
            continue;
        }
        let Some(p) = sample(&sh.boundary, &sh.openings) else { continue };
        if !geom::contains(boundary, p) {
            continue;
        }
        let crossing = geom::ring_edges(&sh.boundary).any(|(a, b)| {
            rooms
                .iter()
                .flat_map(|r| std::iter::once(&r.region.outer).chain(&r.region.holes))
                .flat_map(|ring| geom::ring_edges(ring))
                .any(|(c, d)| crosses(a, b, c, d))
        });
        if crossing {
            return Err(format!(
                "shaft {shaft_id} crosses a room boundary in this phase, so {} {id} is not cut into regions; \
                 move the shaft wholly into one room or give the whole element its composition by phase",
                e.category()
            ));
        }
        holes.push(sh.boundary.clone());
    }
    // An opening crossing a room boundary likewise: it would belong to two regions.
    for opening in openings {
        let crossing = geom::ring_edges(opening).any(|(a, b)| {
            rooms
                .iter()
                .flat_map(|r| std::iter::once(&r.region.outer).chain(&r.region.holes))
                .flat_map(|ring| geom::ring_edges(ring))
                .any(|(c, d)| crosses(a, b, c, d))
        });
        if crossing {
            return Err(format!(
                "an opening of {} {id} crosses a room boundary in this phase, so it is not cut into regions; \
                 move the opening wholly into one room or give the whole element its composition by phase",
                e.category()
            ));
        }
    }
    let mut lines: Vec<(P2, P2)> = geom::ring_edges(boundary).collect();
    for hole in &holes {
        lines.extend(geom::ring_edges(hole));
    }
    for room in &rooms {
        lines.extend(geom::ring_edges(&room.region.outer));
        for hole in &room.region.holes {
            lines.extend(geom::ring_edges(hole));
        }
    }
    // Separators and drawn finish boundaries cut the slab whether or not a room is
    // closed around either side: ceramic at the barbecue, grass over the rest.
    lines.extend(separators);
    for (_, boundary, openings) in drawn {
        lines.extend(geom::ring_edges(boundary));
        for hole in openings {
            lines.extend(geom::ring_edges(hole));
        }
    }
    let mut regions = Vec::new();
    for face in geom::faces(&lines, TOL) {
        if geom::area(&face) <= TOL * TOL {
            continue;
        }
        let Some(p) = sample(&face, &[]) else { continue };
        if !geom::contains(boundary, p) || holes.iter().any(|h| geom::contains(h, p)) {
            continue;
        }
        if wall_rings.iter().any(|ring| geom::contains(ring, p)) {
            continue;
        }
        // A drawn finish region first: the designer delimited it on purpose, inside a
        // room or with no room at all. Then the room, then the rest.
        let name = drawn
            .iter()
            .find(|(_, boundary, openings)| geom::contains(boundary, p) && !openings.iter().any(|o| geom::contains(o, p)))
            .map(|(name, _, _)| name.clone());
        let room = if name.is_some() { None } else { rooms.iter().find(|r| crate::model::region_holds(&r.region, p)).map(|r| r.guid) };
        let own_holes: Vec<Vec<P2>> = holes.iter().filter(|h| sample(h, &[]).is_some_and(|q| geom::contains(&face, q))).cloned().collect();
        regions.push(OutlineRegion { room, name, boundary: crate::commands::tidy(&face), openings: own_holes, span: None, layers: None });
    }
    // In a steady order: a room's regions by room, the rest last, each by where it lies.
    regions.sort_by(|a, b| {
        let key = |r: &OutlineRegion| {
            let c = geom::centroid(&r.boundary);
            (r.room.is_none() && r.name.is_none(), r.room.map(|g| g.as_u128()).unwrap_or(0), c.0, c.1)
        };
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.total_cmp(&b.3))
    });
    Ok(regions)
}

/// The stretches a wall is cut into in the phase at `at`, geometry only: cut where another
/// wall standing then meets its line or a room boundary crosses it, each stretch the room
/// on its interior side (its right), else the room on its exterior side, else the rest.
fn wall_regions(m: &Model, id: Id, e: &Element, at: usize) -> Result<Vec<OutlineRegion>, String> {
    let Element::Wall(w) = e else {
        return Err(refusal(m, e).unwrap_or_else(|| "not a wall".into()));
    };
    let length = w.start.dist(w.end);
    if length <= TOL {
        return Ok(Vec::new());
    }
    let dir = (w.end - w.start) * (1.0 / length);
    let (rooms, _, _) = rooms_in_phase(m, w.level, at);
    let mut cuts = vec![0.0, length];
    let mut cut_at = |p: P2| {
        let t = (p - w.start).dot(dir);
        if TOL < t && t < length - TOL {
            cuts.push(t);
        }
    };
    for (other_id, other) in &m.elements {
        if *other_id == id || phasing::status(m, other, at).is_none() {
            continue;
        }
        match other {
            Element::Wall(o) if o.room_bounding => {
                if let Some(p) = geom::line_intersection(w.start, w.end, o.start, o.end)
                    && geom::dist_to_segment(p, o.start, o.end) <= TOL
                {
                    cut_at(p);
                }
            }
            Element::RoomSeparator(rs) if m.same(rs.level, w.level) => {
                if let Some(p) = geom::line_intersection(w.start, w.end, rs.start, rs.end)
                    && geom::dist_to_segment(p, rs.start, rs.end) <= TOL
                {
                    cut_at(p);
                }
            }
            _ => {}
        }
    }
    for room in &rooms {
        for ring in std::iter::once(&room.region.outer).chain(&room.region.holes) {
            for (a, b) in geom::ring_edges(ring) {
                if let Some(p) = geom::line_intersection(w.start, w.end, a, b)
                    && geom::dist_to_segment(p, a, b) <= TOL
                {
                    cut_at(p);
                }
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() <= TOL);
    // A door or a window astride a cut would belong to two stretches.
    if let Some(guid) = m.elements.guid(id) {
        for (opening_id, opening) in &m.elements {
            let host = match opening {
                Element::Door(o) | Element::Window(o) => o.host,
                _ => continue,
            };
            if host != guid {
                continue;
            }
            let offset = match opening {
                Element::Door(o) | Element::Window(o) => o.offset,
                _ => 0.0,
            };
            let half = m.opening_type(opening).map_or(0.0, |t| t.width / 2.0);
            if cuts.iter().any(|t| offset - half + TOL < *t && *t < offset + half - TOL) {
                return Err(format!(
                    "opening {opening_id} crosses a room boundary along wall {id} in this phase, so the wall \
                     is not cut into regions; move the opening wholly into one stretch or give the whole \
                     wall its composition by phase"
                ));
            }
        }
    }
    let half = m.wall_thickness_at(w, m.phases.get(at).map(String::as_str)) / 2.0;
    let room_at = |p: P2| rooms.iter().find(|r| crate::model::region_holds(&r.region, p)).map(|r| r.guid);
    let mut regions: Vec<OutlineRegion> = Vec::new();
    for pair in cuts.windows(2) {
        let [from, to] = [pair[0], pair[1]];
        if to - from <= TOL {
            continue;
        }
        let mid = w.start + dir * ((from + to) / 2.0);
        let interior = room_at(mid - dir.perp() * (half + 10.0));
        let room = interior.or_else(|| room_at(mid + dir.perp() * (half + 10.0)));
        match regions.last_mut() {
            Some(last) if last.room == room => {
                if let Some(span) = &mut last.span {
                    span[1] = to;
                }
            }
            _ => regions.push(OutlineRegion {
                room,
                name: None,
                boundary: Vec::new(),
                openings: Vec::new(),
                span: Some([from, to]),
                layers: None,
            }),
        }
    }
    Ok(regions)
}

/// The regions `id` is cut into in `phase`, geometry only, or why it may not be: a shaped
/// or sloped floor, a sloped ceiling, an opening or a shaft crossing the frontier.
pub fn compute(m: &Model, id: Id, phase: &str) -> Result<Vec<OutlineRegion>, String> {
    let e = m.elements.get(id).ok_or_else(|| format!("no element {id}"))?;
    if let Some(why) = refusal(m, e) {
        return Err(why);
    }
    let at = phasing::index(m, phase).ok_or_else(|| format!("unknown phase `{phase}`"))?;
    match e {
        Element::Wall(_) => wall_regions(m, id, e, at),
        // The drawn finish regions in force there are cut again along their drawn
        // boundaries, so a recut — a wall drawn, deleted or moved — never loses one.
        _ => slab_regions(m, id, e, at, &drawn_in_force(m, e, phase, None, None)),
    }
}

/// The drawn finish regions in force in `phase`, as seeds for a recut: the named regions
/// of the snapshot there, less `without`, with `with` (a name and its drawn boundary)
/// replacing any of that name.
fn drawn_in_force(m: &Model, e: &Element, phase: &str, without: Option<&str>, with: Option<(String, Vec<P2>)>) -> Vec<Drawn> {
    let mut seeds: Vec<Drawn> = outline_at(m, e, Some(phase))
        .map(|snapshot| {
            snapshot.regions.iter().filter_map(|r| r.name.clone().map(|name| (name, r.boundary.clone(), r.openings.clone()))).collect()
        })
        .unwrap_or_default();
    seeds.retain(|(name, _, _)| Some(name.as_str()) != without && with.as_ref().is_none_or(|(n, _)| n != name));
    if let Some((name, boundary)) = with {
        seeds.push((name, boundary, Vec::new()));
    }
    seeds
}

/// The regions `id` is cut into in `phase` with one drawn finish region delimited by
/// `boundary` under `name` — or, `boundary` none, with that drawn region let go and its
/// ground back to the room or the rest around it. The drawn boundary is stored in the
/// snapshot, so it survives every later recut.
pub fn compute_drawn(m: &Model, id: Id, phase: &str, name: &str, boundary: Option<Vec<P2>>) -> Result<Vec<OutlineRegion>, String> {
    let e = m.elements.get(id).ok_or_else(|| format!("no element {id}"))?;
    if let Some(why) = refusal(m, e) {
        return Err(why);
    }
    if matches!(e, Element::Wall(_)) {
        return Err(format!(
            "a drawn finish region delimits part of a floor or a ceiling; wall {id} is cut into stretches along its line,              each given its build-up by its room"
        ));
    }
    let at = phasing::index(m, phase).ok_or_else(|| format!("unknown phase `{phase}`"))?;
    let seeds = drawn_in_force(m, e, phase, Some(name), boundary.map(|b| (name.to_string(), b)));
    slab_regions(m, id, e, at, &seeds)
}

/// A point that says where a region lies, for telling which old region a new one came from.
fn region_sample(r: &OutlineRegion) -> Option<P2> {
    match r.span {
        Some([from, to]) => Some(P2((from + to) / 2.0, 0.0)),
        None => sample(&r.boundary, &r.openings),
    }
}

/// Whether new region `new` came from old region `old`, by where they lie: one's sample
/// point in the other (a stretch's midpoint in the other's span, a region's inner point in
/// the other's outline).
fn came_from(new: &OutlineRegion, old: &OutlineRegion) -> bool {
    match (new.span, old.span) {
        (Some([a, b]), Some([c, d])) => {
            let (n, o) = ((a + b) / 2.0, (c + d) / 2.0);
            (c - TOL <= n && n <= d + TOL) || (a - TOL <= o && o <= b + TOL)
        }
        (None, None) => {
            let inside = |p: Option<P2>, r: &OutlineRegion| {
                p.is_some_and(|p| geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| geom::contains(o, p)))
            };
            inside(region_sample(old), new) || inside(region_sample(new), old)
        }
        _ => false,
    }
}

/// New regions with the compositions of the old ones they came from: a region that is one
/// old region moved or split keeps its own composition; a region two old ones united into
/// keeps none — the finish is the designer's to redo, and the system picks no side.
pub fn preserve(old: &[OutlineRegion], mut new: Vec<OutlineRegion>) -> Vec<OutlineRegion> {
    for region in &mut new {
        // A drawn finish region is itself by name, wherever the frontier moved: it keeps
        // its composition through a recut that also touches the ground around it.
        if let Some(name) = &region.name
            && let Some(one) = old.iter().find(|o| o.name.as_ref() == Some(name))
        {
            region.layers = one.layers.clone();
            continue;
        }
        let from: Vec<&OutlineRegion> = old.iter().filter(|o| came_from(region, o)).collect();
        region.layers = match from.as_slice() {
            [one] => one.layers.clone(),
            _ => None,
        };
    }
    new
}

/// Whether two region lists are the same division, geometry and identity, within a
/// millimetre: following the boundary then writes nothing.
fn same_division(a: &[OutlineRegion], b: &[OutlineRegion]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ring_same = |x: &[P2], y: &[P2]| x.len() == y.len() && x.iter().all(|p| y.iter().any(|q| p.dist(*q) <= TOL));
    a.iter().zip(b).all(|(x, y)| {
        x.room == y.room
            && x.name == y.name
            && match (x.span, y.span) {
                (Some(s), Some(t)) => (s[0] - t[0]).abs() <= TOL && (s[1] - t[1]).abs() <= TOL,
                (None, None) => ring_same(&x.boundary, &y.boundary) && x.openings.len() == y.openings.len(),
                _ => false,
            }
    })
}

/// Every element that can carry an outline, with the snapshots it carries.
fn outlined(m: &Model) -> Vec<(Id, Vec<OutlineSnapshot>)> {
    m.elements.iter().filter_map(|(id, e)| outlines_of(e).filter(|o| !o.is_empty()).map(|o| (*id, o.clone()))).collect()
}

/// The outline snapshots brought up to date with what the command that made the model of
/// `before` changed: a wall drawn in a phase after an existing floor, ceiling or wall was
/// made, dividing it into two or more regions there, writes its snapshot in that phase —
/// drawing the wall is the command, no separate one — and every snapshot already standing
/// follows the boundary as it now is, keeping each region's composition by its room. A
/// project with no snapshot and no such wall pays a look at what changed and nothing more.
pub(crate) fn follow(s: &mut Session, before: &Model) -> Result<(), String> {
    let m = &s.model;
    let changed: Vec<Id> = match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) => ids.into_iter().collect(),
        Changed::All => m.elements.keys().copied().collect(),
    };
    let types_changed = !std::ptr::eq(&*m.types, &*before.types)
        && (m.types.wall != before.types.wall || m.types.floor != before.types.floor || m.types.ceiling != before.types.ceiling);
    let phases_changed = m.phases != before.phases;
    // A wall this command made: in the model now, not in `before` (a copy, an array's or a
    // group's wall counts as drawn; undoing a deletion restores its snapshot with it, and
    // following then finds the same division and writes nothing).
    let new_walls: Vec<Id> = changed
        .iter()
        .copied()
        .filter(|id| {
            matches!(m.elements.get(*id), Some(Element::Wall(w)) if w.room_bounding && w.panel_of.is_none())
                && before.elements.get(*id).is_none()
        })
        .collect();
    // A room separator drawn likewise: it cuts a floor or a ceiling into finish regions
    // with no room closed on either side, so drawing it in a later phase activates too.
    let new_separators: Vec<Id> = changed
        .iter()
        .copied()
        .filter(|id| matches!(m.elements.get(*id), Some(Element::RoomSeparator(_))) && before.elements.get(*id).is_none())
        .collect();
    let standing = outlined(m);
    let boundary_changed = types_changed
        || phases_changed
        || changed.iter().any(|id| {
            [m.elements.get(*id), before.elements.get(*id)].into_iter().flatten().any(|e| {
                matches!(
                    e,
                    Element::Wall(_)
                        | Element::Room(_)
                        | Element::RoomSeparator(_)
                        | Element::Floor(_)
                        | Element::Ceiling(_)
                        | Element::Level(_)
                        | Element::Shaft(_)
                        | Element::Column(_)
                        | Element::StructuralColumn(_)
                )
            })
        });
    if new_walls.is_empty() && new_separators.is_empty() && (standing.is_empty() || !boundary_changed) {
        return Ok(());
    }
    // The snapshots each element ends with, worked out against the model as it stands and
    // applied after: geometry reads the model, preservation reads this map.
    let mut ending: BTreeMap<Id, Vec<OutlineSnapshot>> = standing.into_iter().collect();
    if boundary_changed {
        for (id, snapshots) in ending.clone() {
            let mut next = snapshots.clone();
            for snapshot in &mut next {
                // A snapshot whose element may no longer be cut (a slope given it since)
                // stands as it was: following never breaks what exists.
                if let Ok(regions) = compute(m, id, &snapshot.phase)
                    && !regions.is_empty()
                    && !same_division(&snapshot.regions, &regions)
                {
                    snapshot.regions = preserve(&snapshot.regions, regions);
                }
            }
            ending.insert(id, next);
        }
    }
    // A boundary actor changed — a wall demolished, deleted or moved, a room or a
    // separator come or gone: a later phase with no snapshot of its own follows too,
    // where the division there is no longer the one it inherits. A wall demolished in
    // New Construction still bounds New Construction, drawn demolished; the phase after
    // is where the regions unite, and that phase gets its snapshot then. A phase merely
    // looked at, or added, writes nothing: this runs only on the actor's change.
    let actor_changed = changed.iter().any(|id| {
        [m.elements.get(*id), before.elements.get(*id)]
            .into_iter()
            .flatten()
            .any(|e| matches!(e, Element::Wall(_) | Element::Room(_) | Element::RoomSeparator(_)))
    });
    if actor_changed {
        for (id, snapshots) in ending.clone() {
            let Some(first) = snapshots.iter().filter_map(|x| phasing::index(m, &x.phase)).min() else { continue };
            let mut next = snapshots;
            let mut inherited: Vec<OutlineRegion> = Vec::new();
            for at in first..m.phases.len() {
                let phase = m.phases[at].clone();
                if let Some(snapshot) = next.iter().find(|x| x.phase == phase) {
                    inherited = snapshot.regions.clone();
                    continue;
                }
                if let Ok(regions) = compute(m, id, &phase)
                    && !regions.is_empty()
                    && !same_division(&inherited, &regions)
                {
                    let regions = preserve(&inherited, regions);
                    inherited = regions.clone();
                    let _ = OutlineSnapshot::set(&mut next, &m.phases, OutlineSnapshot { phase, regions });
                }
            }
            ending.insert(id, next);
        }
    }
    // Activation: each wall drawn in a phase after an element was made, dividing it there.
    let mut activations: Vec<(Id, usize)> = Vec::new();
    for wall_id in &new_walls {
        let Some(wall) = m.elements.get(*wall_id) else { continue };
        let at = created_at(m, wall);
        if at == 0 {
            continue;
        }
        let Element::Wall(w) = wall else { continue };
        for (id, e) in &m.elements {
            if id == wall_id || outlines_of(e).is_none() || before.elements.get(*id).is_none() {
                continue;
            }
            if created_at(m, e) >= at {
                continue;
            }
            // Standing in that phase, and not coming down in it.
            if !matches!(phasing::status(m, e, at), Some(Status::New | Status::Existing)) {
                continue;
            }
            let near = match e {
                Element::Floor(f) => m.bounding(w, f.level),
                Element::Ceiling(c) => m.bounding(w, c.level),
                Element::Wall(o) => {
                    m.same(o.level, w.level)
                        && geom::line_intersection(o.start, o.end, w.start, w.end).is_some_and(|p| {
                            geom::dist_to_segment(p, o.start, o.end) <= TOL && geom::dist_to_segment(p, w.start, w.end) <= TOL
                        })
                }
                _ => false,
            };
            if near {
                activations.push((*id, at));
            }
        }
    }
    for separator_id in &new_separators {
        let Some(separator) = m.elements.get(*separator_id) else { continue };
        let at = created_at(m, separator);
        if at == 0 {
            continue;
        }
        let Element::RoomSeparator(rs) = separator else { continue };
        for (id, e) in &m.elements {
            let (level, boundary) = match e {
                Element::Floor(f) => (f.level, &f.boundary),
                Element::Ceiling(c) => (c.level, &c.boundary),
                _ => continue,
            };
            if before.elements.get(*id).is_none() || created_at(m, e) >= at || !m.same(level, rs.level) {
                continue;
            }
            if !matches!(phasing::status(m, e, at), Some(Status::New | Status::Existing)) {
                continue;
            }
            if geom::contains(boundary, rs.start) || geom::contains(boundary, rs.end) {
                activations.push((*id, at));
            }
        }
    }
    activations.sort_unstable();
    activations.dedup();
    for (id, at) in activations {
        let Some(phase) = m.phases.get(at).cloned() else { continue };
        // Refused (a shaped floor, an opening astride the frontier): the wall stands, the
        // element simply does not activate.
        let Ok(regions) = compute(m, id, &phase) else { continue };
        if regions.len() < 2 {
            continue;
        }
        let snapshots = ending.entry(id).or_default();
        if snapshots.iter().any(|s| s.phase == phase) {
            continue;
        }
        let old: Vec<OutlineRegion> = OutlineSnapshot::at(snapshots, &m.phases, &phase).map_or_else(Vec::new, |s| s.regions.clone());
        let regions = preserve(&old, regions);
        let _ = OutlineSnapshot::set(snapshots, &m.phases, OutlineSnapshot { phase, regions });
    }
    apply(s, ending);
    Ok(())
}

/// [`follow`] of every snapshot standing, whatever changed: what a file read needs, and
/// what the tests hold `follow` to. Activation is not repeated here — a wall already drawn
/// has its snapshot or was refused — so this is following the boundary alone, and it is
/// idempotent on a model `follow` has already brought up to date.
#[cfg(test)]
pub(crate) fn follow_all(s: &mut Session) -> Result<(), String> {
    let standing = outlined(&s.model);
    let mut ending: BTreeMap<Id, Vec<OutlineSnapshot>> = BTreeMap::new();
    for (id, snapshots) in standing {
        let mut next = snapshots;
        for snapshot in &mut next {
            if let Ok(regions) = compute(&s.model, id, &snapshot.phase)
                && !regions.is_empty()
                && !same_division(&snapshot.regions, &regions)
            {
                snapshot.regions = preserve(&snapshot.regions, regions);
            }
        }
        ending.insert(id, next);
    }
    apply(s, ending);
    Ok(())
}

fn apply(s: &mut Session, ending: BTreeMap<Id, Vec<OutlineSnapshot>>) {
    for (id, snapshots) in ending {
        let m = s.model_mut();
        if let Some(outlines) = m.elements.get_mut(id).and_then(outlines_mut)
            && *outlines != snapshots
        {
            *outlines = snapshots;
        }
    }
}

/// A region's outline in pieces, less its openings: what a solid of it is made of.
pub fn region_pieces(region: &OutlineRegion) -> Vec<Vec<P2>> {
    if region.openings.is_empty() {
        return vec![region.boundary.clone()];
    }
    let mut lines: Vec<(P2, P2)> = geom::ring_edges(&region.boundary).collect();
    for opening in &region.openings {
        lines.extend(geom::ring_edges(opening));
    }
    geom::faces(&lines, TOL)
        .into_iter()
        .filter(|face| geom::area(face) > TOL * TOL)
        .filter(|face| {
            sample(face, &[]).is_some_and(|p| geom::contains(&region.boundary, p) && !region.openings.iter().any(|o| geom::contains(o, p)))
        })
        .collect()
}

/// What of an element's outline no region covers — under the walls standing in the phase,
/// mostly — in pieces, less its openings: it stands with the element's composition.
pub fn remainder_pieces(boundary: &[P2], openings: &[Vec<P2>], regions: &[OutlineRegion]) -> Vec<Vec<P2>> {
    let mut lines: Vec<(P2, P2)> = geom::ring_edges(boundary).collect();
    for opening in openings {
        lines.extend(geom::ring_edges(opening));
    }
    for region in regions {
        lines.extend(geom::ring_edges(&region.boundary));
    }
    geom::faces(&lines, TOL)
        .into_iter()
        .filter(|face| geom::area(face) > TOL * TOL)
        .filter(|face| {
            sample(face, &[]).is_some_and(|p| {
                geom::contains(boundary, p)
                    && !openings.iter().any(|o| geom::contains(o, p))
                    && !regions.iter().any(|r| geom::contains(&r.boundary, p))
            })
        })
        .collect()
}
