# Split and merge by room — plan

Draft design, opened so the work has a visible owner and is not duplicated.
This is the last of the phasing fronts: it touches floors, walls and ceilings,
so it is designed after their compositions by phase exist.

## The cases, from a real renovation

- One wood floor runs through a bedroom, under the wall, and into the strip
  beside the bathroom. The finish should stop at each room's boundary; today
  the only way is to shrink one floor's outline by hand and draw a second
  floor, losing the element's history and its compositions by phase.
- An open basement becomes three rooms — office, atelier, laundry — plus a
  corridor. One floor becomes three, and the laundry, a wet area, gets ceramic
  where the rest keeps wood. Splitting is not only into two.
- The inverse: several rooms lose the walls between them in demolition and
  become one space. Their floors should become one element again.

## Design

- **Room and Area already know where one room ends and the next begins**; use
  that boundary as the common frontier floors, walls and ceilings answer to,
  instead of each element inventing its own cut.
- A real **split**: one element becomes N pieces along room boundaries, each
  inheriting type, level, phase created and compositions by phase, then
  living its own life — its own finish in the next phase, its own demolition.
- A real **merge**: pieces whose separating walls are demolished become one
  element again. Open question: when the finishes differed, does one win, or
  does the merged element keep per-region compositions until a later phase
  decides?
- Split Element today divides walls and lines; Edit Boundary reshapes one
  floor's perimeter; shape editing is falls, not cutting. None of them is
  this, and redrawing a new floor is exactly the workaround to retire.

## Neighbours already in main

- Area plans (area lines, areas, Area Summary) are new infrastructure next to
  this idea: a drawn frontier, though not yet an element cut by room.
- Room finish quantities are being worked on separately and are a direct
  consumer: once a floor is cut by room, that is the takeoff that must add up.

## State

Design stage, deliberately last. Floors by phase are in main (#1002), walls
are in #1198, ceilings and beam/column finishes are their own fronts. This
branch starts with this document so the front is visible.
