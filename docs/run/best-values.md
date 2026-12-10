# Finding the best values

Which number of packers, which buffer size, which routing rule gives the best result? Rather than compare a few scenarios by hand, SimuLancer tries the values of the decisions the model offers and picks the best with a statistical guarantee: if one is better than the rest by at least the difference that matters, it finds it with at least 95% probability. How it does that is in [Choosing the best of several](../methods/comparisons.md#choosing-the-best-of-several) and [Finding the best values](../methods/comparisons.md#finding-the-best-values), in Methods.

## Trying every value of one decision

=== "Web app"

    On the **Simulation** page, **Try every value** (or **Try every option**) next to a decision compares every option of a choice, or every value of a number from its minimum to its maximum (up to 12), with the current setup at once, without saving scenarios. *Which does best* says which does best on each result, or which could be as good.

=== "HTTP API"

    A comparison with a scenario per value:

    ```python
    requests.post(f"{api}/comparisons", json={"project": "packing-line", "scenarios": [
        {"name": f"{n} packers", "decisions": {"packer_capacity": n}} for n in (2, 3)]})
    ```

    Its `ranking` names the best for each result with a direction. See [HTTP API](../api.md#get-apiv1comparisons-and-get-apiv1comparisonsid).

## Finding the best values of several decisions

=== "Web app"

    On the **Simulation** page, **Find the best values…**, under the decisions:

    1. Tick the decisions, up to six.
    2. *Best for*: the key result to make best (higher or lower, as the result says).
    3. *Differences under (%) don't matter*: the smallest difference worth finding, 2% by default.
    4. Optionally, *Only where* another key result keeps a target ("Lead time at most 30 min"), and *Look wider first* to start the search from the best of combinations spread over the decisions' whole ranges.
    5. **Find the best.**

    [![The search's result on the conveyor line: two decisions changed in two steps, then it stays](../images/find-best-values.webp)](../images/find-best-values.webp)

    - **With one or two decisions,** it tries every combination, adding replications in stages only to the combinations still in the running.
    - **With three to six,** it searches from the current values one step at a time, and stops when no step away is better by the difference that matters: the best nearby.

    The result card says which values won, the path the search took, and whether the best keeps the target.

=== "HTTP API"

    The Simulation page drives the selection through two routes: each stage is an ordinary comparison, and `POST /api/v1/select` says which alternatives stay and how many replications the next stage needs. A script can do the same:

    ```python
    import time, requests

    api = "http://simulator:8080/api/v1"

    def compare(scenarios, replications=None):
        request = {"project": "packing-line", "scenarios": scenarios}
        if replications:
            request["replications"] = replications
        c = requests.post(f"{api}/comparisons", json=request).json()
        while (c := requests.get(f"{api}/comparisons/{c['id']}").json())["status"] in ("queued", "running"):
            time.sleep(0.5)
        return c

    alternatives = [{"name": f"{n} packers", "decisions": {"packer_capacity": n}} for n in (1, 2, 3)]
    c = compare(alternatives)
    first, k = c["replications"], len(alternatives) + 1  # the current setup is one more
    step = {"comparison": c["id"], "result": "Lead time", "first": first, "alternatives": k, "share": 0.02}
    while True:
        answer = requests.post(f"{api}/select", json=step).json()
        names = [s["name"] for s in answer["survivors"]]
        if answer["next"] is None:
            break
        c = compare([a for a in alternatives if a["name"] in names], answer["next"])
        step = {**step, "comparison": c["id"], "candidates": names, "difference": answer["difference"]}
        step.pop("share", None)
    print("best:", names[0])
    ```

    `constraint` adds a target on another key result. The search over three to six decisions, which builds each step's alternatives, is the page's, not the API's. See [HTTP API](../api.md#post-apiv1select).

=== "Command line and Python"

    Not yet: the command line and the Python package compare models and scenarios, and leave choosing the best to you. The [Python package](https://simulancer.github.io/simulancer-python/) can run a sweep of values and compare each with the base on common random numbers:

    ```python
    import simulancer

    line = simulancer.Model("packing-line.yaml")
    for n in (2, 3):
        c = simulancer.compare(line, {"servers.packer.capacity": n})
        print(n, c.measures.query("measure == 'time in system'")[["difference", "half_width"]])
    ```

    Unlike the Simulation page, that's no selection procedure: with many values, check the best against the others before trusting it.

## Notes

- **Only decisions are searched:** the values the modeler offered, within their limits. A number that isn't a decision isn't tried.
- **The search finds the best nearby,** not always the best anywhere: two decisions that only help together can be missed from the current values. *Look wider first* reaches farther, without trying every combination.
- **It isn't a metaheuristic** like OptQuest's: each candidate gets replications to be compared honestly, which limits how many it can try.
