# Where it shows up

People as a resource are in most real models. In the other templates of the New project gallery (as they are at the time of writing; their pages say more):

- **Assembly line** (complete): one technician on two shifts does the rework. A resource with a schedule, needed by one server: rework waits when the technician is busy or off shift.
- **Warehouse** (complete): eight pick stations but five pickers, so the pickers, not the stations, limit picking. A server's capacity and a resource's capacity are two different limits.
- **Bank branch** (complete): tellers and account advisors with staff hours. The tellers' number changes with the decision on the Simulation page, while the counters stay five.
- **Bike assembly** (concept): fitters on two shifts, and curing carts that each bike takes at assembly and gives back at the end of curing: the same `takes` and `gives_back` this template uses to hold a machine from loading to unloading.

None of them walks its people yet: this template is the one where walking changes the results. Complete templates on their way use the same ideas: an emergency department with doctors and nurses on 24-hour shifts and beds held from admission to discharge, and a supermarket with one attendant for the self-checkouts.

The same pattern, a unit held across several steps, also models beds from admission to discharge, fixtures that travel with a part, and kanban or CONWIP cards.

Machine interference itself shows up wherever one person tends machines that run on their own: CNC and injection-molding cells, textile looms, automatic test benches, laundry machines, a pharmacy's dispensing robots. In services it's the same idea with other names: one nurse for several patients on infusion, one attendant for a row of self-checkouts.

Back to [the home page](../README.md), or to [Experiments](experiments.md).
