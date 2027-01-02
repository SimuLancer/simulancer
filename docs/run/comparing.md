# Comparing scenarios

Is the change better than what there is now, and by how much? A comparison runs the current setup and each scenario on the **same random numbers**: the same arrivals, the same process times, the same failures. So a difference comes from the change, not from luck, and each one gets a narrow 95% confidence interval and a verdict. See [Comparing scenarios](../methods/comparisons.md) in Methods for why this works.

## Comparing

=== "Web app"

    On the **Simulation** page, tick the scenarios and click **Compare with the current setup**. Each result shows its change, its range and a judgment in words: *"Lead time: 9.10 min → 7.24 min, down 20% (between 18% and 23%) · better"*.

    [![The comparison, in a table and in words](../images/tutorial/comparison.webp)](../images/tutorial/comparison.webp)

    With two scenarios or more, *Which does best* names the best alternative for each result, or the ones that could be as good.

    **Download as Excel**, by the comparison's title, gives the same as a workbook: each scenario's key results against the current setup (now, the scenario, the change, its range, the verdict and the sentence), then every measure of each alternative, a sheet each, as numbers to chart or paste into a presentation.

=== "Command line"

    ```console
    $ simulancer compare examples/conveyor-line.yaml examples/conveyor-line-longer-c2.yaml
    ...
    sink shipping
      throughput        55.9 /h    57.0 /h     +1.1 /h    ± 0.1 /h  higher
      time in system  25.76 min  30.80 min   +5.04 min  ± 0.51 min  higher

    Common random numbers made the confidence intervals 5.9× narrower (median) than independent runs would.
    ```

    The second file is a [scenario](../scenarios.md) or another model. Both must share their experiment settings: seed, replications, warm-up and run length. `comparison.json` goes to `--output-dir`. See [Command line](../cli.md#compare).

=== "Python"

    ```python
    import simulancer

    line = simulancer.Model("conveyor-line.yaml")
    comparison = simulancer.compare(line, {"conveyors.c2.length": "16 m"}, replications=30)
    comparison.measures  # base, scenario, difference, half_width and verdict per measure
    print(comparison.text)
    ```

=== "HTTP API"

    ```python
    import time, requests

    api = "http://simulator:8080/api/v1"
    c = requests.post(f"{api}/comparisons", json={"project": "two-cells", "scenarios": [
        {"name": "Second inspector", "decisions": {"inspectors": 2}},
        {"name": "Faster repairs", "decisions": {"mill_b_repairs": "faster_crew"}}]}).json()
    while (c := requests.get(f"{api}/comparisons/{c['id']}").json())["status"] in ("queued", "running"):
        time.sleep(0.5)
    for s in c["scenarios"]:
        for r in s["results"]:
            print(s["name"], r["sentence"])
    ```

    Up to 12 scenarios, saved ones by id or written in the request. See [HTTP API](../api.md#post-apiv1comparisons).

## Reading a comparison

- **The change** is the paired difference, scenario minus current, with its 95% interval.
- **The verdict:**
    - *higher* or *lower* when the interval excludes zero;
    - *no clear difference* (*no clear change* on the page) when it includes zero;
    - *identical* when every replication gave the same value.
- **The judgment** (web app and HTTP API) turns the verdict into *better* or *worse* for results with a direction. A clear change under 1% (or 1 point, for shares of time) is *too small to matter*.
- **More replications:** for no clear change that isn't small, the page says about how many replications would narrow the range to ± 1%.
- **Many scenarios, many results:** some small differences will look clear by chance. Treat a single surprising *better* among many with care, and confirm it with more replications.

## Notes

- **Same settings:** a paired comparison needs the same seed, replications, warm-up and run length on both sides; the command line refuses two models whose settings differ.
- **Runs are reused:** on the web app and HTTP API, a run of an identical model with the same replications, by the same version of SimuLancer, isn't run again.
- **To pick the best of many values,** rather than compare a few scenarios, see [Finding the best values](best-values.md).
