# The plan after version 1: start here

*Pilot OS is a working name. Written on 24 December 2026. Everything in this folder is a plan. Nothing in it is a result: no speed and no safety of Pilot OS has been measured yet.*

This folder says what comes after version 1, and what version 1 must do now so that it stays possible. Four agents wrote the parts. Four other agents attacked them and found about 120 faults. This index and the list of changes were written after those faults were checked and the files were made to agree.

This file decides nothing. It tells you which file answers which question, what changed against [design.md](../design.md), and which decisions are waiting.

## The files

**[road.md](road.md): the road.** Seven stages, from version 1 to a system that companies build on. For each stage it says what is built, which tests end it, what it needs from outside, and when we stop or change course. It says exactly what the first public release contains. It has the order of the work, one table of how many lines of protected code each wish costs, and one list of all numbers and names that the other files use.

**[speed.md](speed.md): speed.** Where Pilot OS can be much faster, and where it will be slower than Linux. The one place for large gains is getting, copying, resetting and taking back a whole prepared world. The file says how copies of a world are built, what they cost, how each number is measured against the best Linux tools, and which rows we expect to lose.

**[linux-programs.md](linux-programs.md): Linux programs.** We cannot promise every Linux program. We promise a tested list that grows: first a shell and npm, then git, Python, C and agent programs, then Go, Rust, Java, databases and a browser without a window. Each step has its programs, its tests and its traps. For software that needs a real Linux, such as Docker with all features, the file plans a real Linux inside a world, with the conditions under which that can be built.

**[any-ai.md](any-ai.md): working with any AI.** "Any AI in any way" cannot be tested. The file replaces it with four sentences that each have a test. It has the exact rules for the way an agent inside Pilot OS reaches its model: your key is added below root, the request passes unchanged, every call is recorded, and limits count calls and bytes. It also covers MCP, ACP, local models and screens.

**[claims.md](claims.md): what we may say in public.** Three lists: what may be said today, what may be said only after a named test has passed, and what must never be said. It also has the lines that every release must carry, such as "not yet checked by an outside party".

**[decisions-for-the-owner.md](decisions-for-the-owner.md): the decisions.** 29 decisions that no coding agent may take. For each: the question, the options, what each gains and gives up, and what happens if nothing is decided.

**[changes-to-v1.md](changes-to-v1.md): what version 1 must change.** Nine small changes to the build plan of version 1, so that the later plan stays possible; three of them are needed now. Then advice for the builders, new wording for design.md and the README, and a list of what belongs to later stages.

**State on 26 December 2026.** Decisions 10, 16, 17 and 30 are taken: no patent, everything is published, and design.md and the README have the new wording. A comparison with NVIDIA's open-source tools ([rivals-nvidia.md](../rivals-nvidia.md)) made the claims smaller once more and added one line of work: the door as an add-on for OpenShell (road.md, N19).

## The five most important changes against the first design.md

*These five changes are now in design.md. The quotes below are from its first version.*

**1. Linux programs: a tested list, not "yes".** design.md says "Yes. npm runs unchanged." The evidence allows this much: npm is the first test, and after it comes a public list of tested programs that grows with every release. No system that is not Linux runs every Linux program. A browser without a window is planned on our own layer. Docker with all its features needs a real Linux inside a world. That needs a PC with an Intel processor, it will not work when Pilot OS itself runs on Windows or on a Mac, and by today's estimates its code does not fit into the protected layer next to everything else.

**2. Speed: honest per operation.** An operating system cannot make agents "1000 times faster": in the largest sample the AI model took 85% of the time and the tools 5%. Pilot OS will be slower than Linux in places at first: every Linux call takes one more hop, and there is one processor. Our own estimate for a package install in the first release is 1.5 to 2.5 times Linux's time. Large gains are possible only where work is skipped. The goal is a copied, reset or taken-back world in thousandths of a second, against seconds for installing again. Linux tools reach that range too. What is ours is that it is built in, covers memory and running programs, and sits below root. Copies of a world are new in the plan; design.md does not have them.

**3. Seven stages, and proof before a real PC.** design.md has six stages. The plan puts a new stage between the first public release and the first real PC: an outside review, a fair comparison with Linux, a count of users, and a public break-in challenge. If that stage fails, no real PC is built, and the plan says what the choices are then. The first public release runs fast only on PCs with an Intel or AMD processor; on newer Macs it is slow. "Approve by phone" is in no stage any more.

**4. Keys and AI models: narrower promises.** design.md says "Any AI that speaks MCP can connect" and "the agent can use your keys but never sees them". The plan says: we list the agent programs and model services we tested. The agent cannot read a key that the system holds, but a service can send a key back or hand out a new one, and the plan closes that way as far as it can. Until the encryption library is checked by someone, no real key is typed into Pilot OS at all: a small program on your own computer holds it. The limits for model calls count calls and bytes, not money. And a model service can fetch pages and call other services by itself; the system cannot see that.

**5. What you must trust, and what is new.** While Pilot OS runs as a virtual machine, the computer below it and the program QEMU must be trusted too, and a fault in QEMU can let an agent reach that computer. Only from the first real PC on is the protected layer, with its libraries, the firmware and the processor, all there is to trust. The protected layer stays at 12,000 lines of our own code, but the wishes for it add up to far more, so some will not be built; the plan has an order. And the list of what is new got shorter: each part exists somewhere already. What we found nowhere is all of them together in one small layer below an agent with full root.

## The decisions that wait

All are in [decisions-for-the-owner.md](decisions-for-the-owner.md), with options and with what happens if nothing is decided. In the order in which they are needed:

**Taken on 26 December 2026**

- **10. A patent:** no. Everything is published.
- **30, 16, 17. The new wording of design.md and the README** is in place. The last stage keeps the name "Rival of Linux", and approval by phone is in no stage.

**Now, because a loss could not be repaired later**

- **9. A second copy of the project**, and later a second place for downloads.
- **8. Dated notes of the design decisions**, in the words of the person who took them.

**Right after version 1 passes**

- **5. Where the speed tests run.** Without a computer that has the needed processor feature, no number about Pilot OS can be published.
- **11. What may cost money**, and in which order.
- **15. Which wish gives way** when the protected layer has no lines left. The plan's order means: no Linux inside for Docker, unless something else is left out.

**Before the first public release**

- **1. The licence.** Without one there is no release.
- **2. The name**, and whether agents may search for it.
- **4. Whether newer Macs and other Arm computers stay out.**
- **6. Keys for real model services** in the tests.
- **13. How users are counted.**
- **14 and 28. Programs of other makers in the download:** agent programs, and the Linux programs themselves.
- **18 to 21, 25, 26. Six choices inside the design,** each with a default the plan can work with: copies in memory only; one processor; how often a running world is saved; what "save now" means for a program; how long the text sent to a model is kept; the first limits for a model.

**Before the proof stage**

- **7. A break-in prize:** how large, and under which rules.
- **12. A second person,** first of all someone who reviews the protected layer. Without a review the road ends at the proof stage.

**Later**

- **3. Who holds the rights;** a company.
- **22 to 24, 27.** Linux inside before the first real PC; a narrow exception for code under another licence; a second way to run Linux programs; whether a paid subscription may be signed in inside a world.

## What nobody knows yet

- How fast anything is on Pilot OS. Every time in these files is a target or an estimate.
- How many lines of protected code version 1 leaves free.
- Whether version 1 starts on a real processor as it is.
- Whether a real model service works through the door. Every test so far used a stand-in.
- Whether anyone wants this. The research found no proof of demand, and the plan counts users before it builds for real PCs.
