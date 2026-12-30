# Rock City great-door fits

The inputs are a private city tree containing the registered R24 GLBs and the original door-house mapping. The current great-door nodes supply the poses. Door 009 and its former house were retired before R22. Door 001 uses the current raised pose. The two city tiers each carry near, middle and far door artwork.

Run these commands from the game checkout, inside the lead's guarded single-core scope. Give each run a new output directory outside the city and checkout.

```sh
export PYTHONPATH=tools OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1
python3 -B tools/city_entrances/survey.py "$city" "$private/source-survey.json"
python3 -B -m city_entrances.build "$city" "$private/source-survey.json" "$private/entrance-overlay"
python3 -B -m city_entrances.verify "$city" "$private/entrance-overlay" "$private/readback.json"
python3 -B -m unittest discover -s tools -p test_city_entrances.py
```

For a pilot, pass `--door NNN` to the build. When a house has several doors, the pilot includes the whole house so the connected room stays coherent. The verifier accepts `--door NNN` to inspect one approach and `--radius` and `--height` in city units.

To replace a few existing rooms, pass `--shell-basis` with the previous overlay and explicitly select the doors. To carve measured foreign geometry strictly inside fitted rooms, run `python3 -B -m city_entrances.interior_cuts "$city" "$private/entrance-overlay/entrances.json" "$private/inset-overlay"`. Pass repeated `--layer` arguments in application order when using the interior cutter or verifier. The last layer supplies each changed model. The verifier checks the digest link at each layer and measures every connection between doors of the same room. Use `--require-clear` when the selected passages are expected to pass.

Use the cutter's `--recipe FILE` to reapply an exact cut after another layer changes the same model. A recipe can specify just one city tier. The output contains only parts where the cut intersects geometry. Use the verifier's `--crouch HEIGHT` to check a second envelope at the same radius and to measure paths from the sill and from inside. Its inward-geometry results check collisions against triangles clipped to the inward side of the door. Floor support in those results still comes from the full model.

The output contains changed models under `city/modules`, a model digest and cut log in `changed_models.json`, and the geometry interface in `entrances.json`. These files form a private overlay for the release integrator. Each base digest must match the model under the corresponding relative path before application. Texture URIs continue to reference the city maps. The builder retains the city's catalogue and heights as read-only inputs.

## Geometry interface

- Positions are in R24 city-root X, Y, Z. The runtime adds its city root offset. The walker scale in the game data is three city units per real metre.
- The original `great-door-{near,middle,far}-NNN` node holds the masonry and ornamental trim. Flat siblings `door-left-{near,middle,far}-NNN` and `door-right-{near,middle,far}-NNN` hold the movable leaves. Their node translations are the hinge pivots. The original frame scale and rest rotation apply to each leaf.
- Open the leaves about local +Y by +90° for the left and −90° for the right. Local +Z points outside. The colliding leaf boxes in `leaf_profiles` are relative to the hinge and use unscaled artwork coordinates.
- Each entry exports the original frame origin and horizontal basis, the sill, inside and rest points, the approach if fitted from a measured exterior surface, and the ramp's ordered centreline. Portal extents use the original unscaled door frame. `needs_exterior_work` reports adjoining obstructions or unavailable landings.
- `entrance-room-{house}` holds the fitted interior in its owning building GLB. All doors of a shared room use the same room ID. `entrance-threshold-NNN` holds the sill transition. Both reuse the building's stone materials.

The survey records exact triangle intersections along its stated probe lines, including nearby parts where they cross the opening or its street. The readback reopens both GLB tiers, checks the original dressings, texture references and closed leaf poses, and samples the actual solid triangles on the fitted route. It reports obstruction depths in the original door frame. A report with exterior or interior obstructions still requires a design or geometry fix at those doors. Runtime loading, traffic and playability need the integration's own checks.
