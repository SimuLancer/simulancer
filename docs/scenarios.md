# Scenarios

A scenario is a model with a few changes: a second packer, a longer buffer, faster repairs. It lists only what changes, so the base model stays one file and every scenario of it stays small. People who decide make them on the Simulation page, from the decisions the modeler offers; a script or an engineer writes them as files or code.

## Making one

=== "Web app"

    1. **The modeler offers decisions.** On the Modeling page, **⚑ Make this a decision** under a number turns it into a decision with limits ("Packers: 1 to 3"). **Offer as an option…** turns a set of edits into a named option of a decision ("Shipping conveyor: faster belt"). They're listed under **Decisions**, in the bar on the left, with the **Results shown** on the Simulation page.
    2. **The modeler publishes** a version. Only published versions reach the Simulation page.
    3. **Whoever decides** clicks **+ New scenario** on the Simulation page, picks values for the decisions, and **Create scenario**.

    [![A new scenario: two packers](images/tutorial/new-scenario.webp)](images/tutorial/new-scenario.webp)

    A scenario made there is stored as its choices and the version it was made on, so it never changes under its user.

=== "Scenario file"

    ```yaml
    format: simulancer-scenario/0.1
    name: two-cells-first-available
    base: two-cells.yaml            # relative to this file
    changes:
      sources.arrivals.output: { rule: first_available }
    ```

    A scenario file works anywhere a model does: `validate`, `run` and `compare`. It uses its base model's layout. The examples include three: `conveyor-line-longer-c2.yaml`, `two-cells-first-available.yaml` and `two-cells-round-robin.yaml`.

=== "Python"

    ```python
    import simulancer

    line = simulancer.Model("two-cells.yaml")
    first_available = line.with_changes({"sources.arrivals.output": {"rule": "first_available"}})
    first_available.run()
    print(first_available.scenario("first available"))  # as a scenario file
    ```

    `with_changes` returns a copy with the changes; `set` changes the model itself. Both use the paths a scenario file does. The [Python package](https://simulancer.github.io/simulancer-python/) can also build a model from nothing.

=== "HTTP API"

    ```python
    import requests

    api = "http://simulator:8080/api/v1"
    requests.post(f"{api}/projects/two-cells/scenarios", json={
        "name": "Second inspector", "version": "latest", "decisions": {"inspectors": 2}})
    ```

    Scenarios through the API are the Simulation page's: decisions by id, with an option id or a number. See [HTTP API](api.md#post-apiv1projectsidscenarios).

## Changes

- **Each change replaces the value at a dotted path:** `conveyors.c2.length`, or `servers.mill.failures.0.downtime` for an item of a list (by index). The last part of the path can also be a key the base doesn't set yet, such as `servers.lathe.capacity`.
- **One change can reach several numbers:** make them [formulas over a variable](definitions/variables.md#numbers-that-follow-a-variable), and change the variable.
- `format`, `name` and `description` go at the top of a scenario file, not among the changes.
- **Errors point at the change that caused them,** at its line in the scenario file: "with this change: unknown variant `round_robn`, expected one of ...". A wrong path says what exists: "`servers` has no `mil_b` (it has: mill_a, mill_b, inspect)".
- **`null` removes what's at the path:** `servers.mill.failures: null` is a mill that never fails. Removing something the base doesn't have is an error, as any wrong path.
- **What's left must be a valid model.** Removing an object means removing its connections too, so for another structure it's simpler to copy the model, or change it from Python.
- **Decisions keep scenarios safe:** a decision's limits and options are the only changes the Simulation page offers, so whoever decides can't break the model.

## Next

- [Comparing scenarios](run/comparing.md): each one against the current setup, on the same random numbers.
- [Finding the best values](run/best-values.md): the values of one or more decisions that give the best key result.
