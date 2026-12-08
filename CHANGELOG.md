# Changelog

## 0.2.0

A new procedural city generator. Re-bake your cities: 0.2 reads 0.1 bakes,
but only a fresh bake gets the new look, and 0.1 can't read 0.2 bakes.

### Towns

- Districts blend along a density gradient instead of ending at a hard
  line. Buildings thin out and get lower towards the edge of town, and
  neighbouring styles mix where districts meet.
- One street grid for the whole map. It turns smoothly between districts and
  lines up with the city's edges and rivers.

### Buildings

- Each building is a rectangle lined up with its street, with a roof and a
  facade from a small rule set per style: steep gables in the old town,
  hipped and flat roofs in the city, podiums, setbacks and plant rooms on
  towers.
- Walls have their own materials (plaster, brick, stone, glass), separate
  from the roof colour. Facades have floors, windows and shop fronts.
- At night the view lights real window panes.

### Countryside

- Fields follow the roads and rivers. They are small near town and large far
  out, with more pasture further away.
- Hedgerows, dirt tracks (`Cell::Track`), woods that take whole fields, and
  farmsteads with a farmhouse, a barn and a yard.
- Procedural bakes carry the field layout, and the view draws field edges,
  hedges, tracks, furrows and farmyards sharp at any zoom.

### API

- `Cell::Roof` has a `level` (how built-up its block is); `Cell::Track` is
  new.
- `baked::BakedCity::fields` and `baked::BakedFields` hold the field layout;
  `baked::WINDOW_PALETTE` marks window panes in building meshes.
- Baked format `HTCITY10`. `load_city` still reads `HTCITY07` to `HTCITY09`.
- `LabelObstacles::viewport` can stay empty: labels then use the whole camera
  viewport.
- Procedural bakes place every map node: `CityView::places` (and
  `BakedCity::places`) give each node's world position. `BakedPlace` has an
  `id`.

### Docs

- `docs/references.md` lists the papers behind the generator.

## 0.1.0

First release: `tmz_map`, `tmz_terrain` and `tmz_map_view`.
