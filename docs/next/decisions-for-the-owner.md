# Pilot OS: decisions that only the owner can take

*Pilot OS is a working name. Written on 24 December 2026. Facts: [research.md](../research.md) and [research-2.md](../research-2.md). The plan these decisions belong to: [road.md](road.md).*

**What this file is**

- A list of 29 decisions that no coding agent may take. Decisions 1 to 14 are about the project, the law and money; each has the question, the options, what each option gains and gives up, one real example, what happens if nothing is decided, and when it is needed. Decisions 15 to 30 are choices inside the design that the plan files leave to the owner; they are shorter (the number 29 is not used).
- It is the one place for decisions. The plan files name them by number and do not repeat them.
- It decides nothing. Where it says "the research found", that is a fact from the research files, not advice.

**What it leaves open**

- Every answer. They belong to the owner.
- Prices and laws for the place where the owner lives. Nobody looked them up, on purpose: no search may carry anything that points to the owner.

**Taken so far**

- 26 December 2026, decision 10: option A. No patent; everything is published.
- 26 December 2026, decision 30: the new wording of design.md and the README is in place. With it the last stage keeps the name "Rival of Linux" (decision 16), and approval by phone is in no stage (decision 17).
- 26 December 2026, the direction after the comparison with NVIDIA's tools ([rivals-nvidia.md](../rivals-nvidia.md)): version 1 is finished as a demonstration, and the door is also tried as an add-on for OpenShell (road.md, N19).

**This is information, not legal advice.** The agents that wrote it are not lawyers. A lawyer is needed before these steps: choosing a licence if money or a partner is near (1); filing a trade mark (2); founding a company or taking money (3, 11); shipping other makers' agent programs, ready-made settings or set-up steps for them (14); the rules and the payment of a prize (7); a patent (10); counting users (13); shipping other people's programs in the image (28); the first public release and any paid offer in the European Union.

## Overview

| No | Decision | Needed before | If nothing is decided |
|---|---|---|---|
| 1 | Which licence? | the first public release (stage 2) | others may read the files but not reuse them; no release |
| 2 | Which name, and may agents search for it? | the first public release | the working name stays and nobody checks it |
| 3 | Who holds the rights? A company? | the first contract, grant body, investor or signed start | the owner holds them as a person |
| 4 | Do Arm computers, Macs included, stay out? | the release text of stage 2 | they stay out; the image starts there slowly, with a warning |
| 5 | Where do the speed tests run? | workflow N1, right after version 1 | no number about Pilot OS can be published; the owner then chooses between a first public release without numbers and no release (road.md, tests R1 and R6) |
| 6 | Keys for real model services? | test R4 in stage 2 | tests use a test model server only, and the release says so |
| 7 | A break-in prize: how large, which rules? | stage 3 | no challenge |
| 8 | Dated notes of the owner's own design decisions? | now | the only record is the history of the coding sessions |
| 9 | A second copy of the repository? | now | GitHub holds the only lasting copy that this project knows of |
| 10 | A patent, yes or no? **Taken: no** | anything that is not yet public is pushed | nothing new is pushed for 7 days after the owner has seen this; then everything is pushed, which is option A |
| 11 | What may cost money, and in which order? | stage 2 (test computer), stage 3 (review) | only free ways are used; then there is no outside review, and the road ends at stage 3 |
| 12 | A second person: who, and for what first? | stage 3 (review), stage 6 (signed start) | no outside review; the status line stays "not checked", stage 3 cannot pass, and the first real PC is not started |
| 13 | How are users counted? | the first public release | downloads are counted and people are asked |
| 14 | Agent programs inside the image? | the first public release | users install them inside Pilot OS themselves |
| 15 | When the trusted lines run out, which wish gives way first? | workflow N0b has counted | the order of road.md, question Q3; by today's estimates that means no Linux guest |
| 16 | The name of the end goal: "Rival of Linux" or "A base for others"? | design.md and the README are changed | design.md's own words stay |
| 17 | Approval by phone: in a later stage, or dropped? | design.md is changed | it is in no stage |
| 18 | Trial copies in memory only? | workflow N4 | yes: they are lost in a power cut |
| 19 | One processor in the first public release? | workflow N4 | yes, with the loss shown in the table |
| 20 | Timer moments on disk every 60 s in place of every 10 s? | workflow N4 | every 10 s, as in version 1 |
| 21 | What does `fsync` mean by default? | workflow N2 | nothing extra: a power cut loses up to 10 s of a world |
| 22 | The Linux guest before the first real PC? | stage 3 has passed | no: after the first real PC |
| 23 | May we write GPL code of our own, as an exception? | the User-Mode Linux trial | no |
| 24 | gVisor's kernel as a "wide mode" in the image? | the gVisor trial has ended with yes | it is offered as a separate download |
| 25 | How long is the text of model requests kept? | workflow N3 | as long as there is room |
| 26 | The first limits of a new model place? | workflow N3 | closed, 0 calls and 0 bytes, until numbers are set |
| 27 | May a world hold a subscription sign-in? | step VB3 of any-ai.md | no: only API keys |
| 28 | Other people's programs in the release image: shipped by us, or fetched by the user's computer? | workflow N6 | fetched and built on the user's computer |
| 30 | The new wording of design.md and the README? **Taken: yes** | those files are pushed again | the present text stays, with the faults that changes-to-v1.md names |

## 1. Which licence?

**The question:** Under which rules may other people use, change and pass on the code?

**True today:** The repository is public on GitHub and has no licence file. GitHub's own documents say what that means: the normal copyright rules apply, so nobody may copy, pass on or build on the work, and other GitHub users may look at it and fork it on GitHub (page "Licensing a repository", opened 24 December 2026). The README says the same. All code is written so that it can be released under MIT or Apache-2.0 (first-version, section 2).

**One fact that touches every option:** AI agents wrote most of the code. In the United States, and very probably in the European Union, code that an AI wrote from prompts alone has no copyright. Only the human parts are protected. No court has ruled on AI-written program code itself yet (research-2, companies, finding 8). So options that live from enforcing copyright (C and D below) stand on the weakest ground. The name does not depend on this (decision 2).

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Apache-2.0 | Easy for people and companies to try and adopt. It contains a patent licence. Foundations such as CNCF expect it. It stopped no purchase that the research found | Anyone, big companies too, may copy, sell or host it without paying. If the owner ever holds a patent, every user gets a licence to it for the published code | NVIDIA OpenShell and Kubernetes (CNCF asks for Apache-2.0). E2B. uv offers MIT or Apache-2.0 |
| B. MIT, alone or as "MIT or Apache-2.0" | The shortest text. As open as A | The same as A. The MIT text does not mention patents at all | Bun (MIT), bought by Anthropic in December 2025. Redox (MIT) got 17,000 dollars of donations in 2025. lumen-os and OpenClaw are MIT |
| C. MPL-2.0: changes to our files must be shared | Improvements to our own files come back. It can still be mixed with closed code | A little more friction. It needs copyright to enforce | Asterinas and OpenTofu. Talos Linux (MPL-2.0) was forked after its maker was sold in September 2026, although the licence did not change |
| D. Readable now, open later (FSL after 2 years, BSL after 4) | Others cannot sell a competing service at once. The code stays readable | It is not "open source" in the usual meaning. Foundations and some companies will not take it. It needs copyright to enforce | Sentry (FSL). Terraform (BSL since 2023): it led to the OpenTofu fork, and was still sold to IBM for 6.4 billion dollars |

Left out of the table, each with its gain and its reason: GPL or AGPL with a paid second licence can pay for a project (Qt had sales of 216.3 million euros in 2025 this way), but it needs strong copyright and one owner of every line. Open first and closed later keeps early users, but it broke trust and caused forks (Redis, Elastic). A licence that shuts out named companies keeps rivals away, but company lawyers avoid it and it may bar the AI tools that build this project. Giving all rights away (0BSD, as chardet did in 2026) is honest about weak copyright and leaves no dispute for later, but gives up all control. The research's table has all nine rows (research-2, companies, finding 7, table and checker's remarks). The owner can ask for any of them.

**The licence also fixes how the project can earn later.** With A, B or C anyone may host or sell it, so money can come from a hosted service of our own, hardware with a partner, paid support or grants, never from the licence itself. D keeps selling a hosted service to ourselves for a time. A paid second licence is the only way to sell the right to use, and it is the one that rests most on copyright. The later decision "how the project earns money" is therefore partly taken here.

**If nothing is decided:** The files stay readable but not reusable. Nobody can lawfully build on them, send in changes or ship them. An outside tester or reviewer has no clear permission to copy and run them. The first public release cannot happen: test R10 asks for a licence file. The research also found that changing a licence after people depend on a project is what caused forks.

**Needed by:** the first public release. Earlier if an outside person is to test or review.

**Lawyer:** yes, in the owner's country, on the question of AI authorship, before any money or partnership.

## 2. Which name, and may agents search for it?

**The question:** Does the project keep its working name, and may agents send that name to search services to see whether it is free?

**Why consent is needed:** A search sends the name to outside services. The rule of this project is that nothing that points to it leaves without the owner's yes. So no name search has been done (research-2, companies, open questions).

**What the research found:** A name is the one right that does not depend on who wrote the code. Forks must take a new name: Valkey, OpenTofu and OpenSearch did, and Debian shipped Firefox as "Iceweasel" for ten years. A United States filing costs 350 dollars per class of goods by one law firm's table. An applicant who lives outside the United States must use a lawyer licensed there. A search comes before a filing. Rules for the name that are too strict anger a community: Rust's draft of 2023 drew protest. A foundation such as CNCF asks that the name is given to it (research-2, companies, findings 7 and 14, table row J, checker's added facts).

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Keep the working name, no search | Nothing leaves. No work | The name may belong to someone else. A change after the release costs trust and reach | Debian had to ship Firefox under another name for ten years, because the name belonged to someone else |
| B. Allow a search for the working name now | A first answer within a day, by web search and public trade mark lists | The name is sent to search services | none found |
| C. Choose two or three other names first, then search them all | A free name is more likely | Time. All the names are sent out | none found |
| D. Give search and filing to a trade mark lawyer | The safest answer, and a filing that holds | Money: the fee and the lawyer | The 350 dollars per class do not include the lawyer |

**If nothing is decided:** The working name stays. Every file keeps the words "working name". Nobody knows whether it is free.

**Needed by:** the first public release (test R10). A filing can wait until it is clear who holds the rights (decision 3).

**Lawyer:** for a filing, yes.

## 3. Who holds the rights? A company?

**The question:** Do the rights and the name stay with the owner as a person, or does a company hold them, and from when?

**What the research found:** A company is needed for signed start, for investors and for most contracts, and it limits personal risk. Signed start asks for a registered legal body, a certificate and two security contacts (research.md, real PC, finding 17). Buyers and investors ask that all rights lie in one place and that the history is clean. If outside people send in code, each should sign an agreement, so that later choices stay open (research-2, companies, finding 7, table row N). A company in the United States costs about 500 dollars to start through one known service and about 100 dollars a year, plus a state tax (finding 14; not checked at the source). Which country fits depends on the owner's country and its tax rules; nobody looked that up. Where the founder and the company sit can decide whether a sale may happen at all: China had Meta's purchase of Manus undone in 2026 (checker's added facts).

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. The owner as a person, for now. A company when the first of these comes: a partner's contract, a grant body, an investor, signed start, a paid offer | No cost and no paperwork today | Personal risk stays. Some partners and grants cannot deal with a person | The research's own order of steps puts the company at the first partner, grant or customer (companies, finding 14) |
| B. A company now | Ready for contracts. The name and the rights can be filed in its name from the start | Money and yearly duties. Tax advice is needed first | NanoCo was founded in early 2026 and raised 12 million dollars in May 2026 |
| C. Later, hand the project to a neutral foundation | Trust from companies that fear a single owner. Donors | The owner gives the name and the accounts away and no longer steers alone. It needs users first: CNCF asks for 5 to 7 adopters | OpenClaw's foundation: "OpenAI is a donor, not an owner". Kubernetes and NVIDIA OpenShell at CNCF |

**If nothing is decided:** The rights stay with the owner as a person. No code from outside people is taken in, so that all rights stay in one hand. No signed start and no paid offer.

**Needed by:** the first contract, grant body or investor. At the latest stage 6 (signed start).

**Lawyer:** yes, and a tax adviser, in the owner's country.

## 4. Do Arm computers, Macs included, stay out?

**The question:** design.md asks it already: Macs and other computers with Arm processors are not in the plan. Is that all right?

**What is known:** Pilot OS is built for Intel and AMD processors. On a computer with an Arm processor, QEMU can run it only by imitating the processor in software (QEMU's build file, opened 24 December 2026). In our own test on an Intel computer, npm ran 26 to 39 times slower that way; on an Arm Mac it was not measured (research-2, speed, finding 12). About a third of developers used macOS at work in Stack Overflow's 2025 survey (32.9%, from write-ups; the survey page itself could not be opened; not every Mac has an Arm processor). Rivals do run on Arm Macs: Docker's free sandbox tool, Apple's own container tool and TimeTravelContainer (research-2, companies, finding 6; Linux programs, findings 8 and 13).

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Stay out. Intel and AMD only | All work goes into one kind of processor | People with Arm Macs cannot use it in earnest | Picobox is x86-64 only, and lumen-os is an x86-64 kernel |
| B. Stay out, but the image starts on Arm in slow emulation with a clear warning | People with Arm Macs can at least look. Almost no extra work | A slow first look can leave a bad memory. The text must say "slow" | none found |
| C. Plan an Arm version after stage 3 has passed | Reaches Arm Macs at full speed | A second set of start code, kernel entry and device fence, to build and to review. Later stages come later | vibeOS is an Arm kernel. The Airlock research system is Arm only |
| D. A try-out on a rented Intel server for people on Arm | They can try it at once | Money for servers. The project becomes a service that must be run and defended | E2B and Daytona sell exactly this, at about 5 US cents per processor-hour |

**If nothing is decided:** Option B: Arm stays out, and the launcher warns.

**Needed by:** the release text of stage 2, because the list of hosts is part of it. Option C can wait until stage 3 has passed.

## 5. Where do the speed tests run?

**The question:** Which computer with hardware virtualization may be used for the tests that give public numbers?

**Why it matters:** The build machine has no hardware virtualization. Everything runs in emulation there, 26 to 39 times slower, and no number from emulation may be published (claims.md, rule F2). Without such a computer there is also no proof that version 1 works on a real processor.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. GitHub's hosted test machines | Free and unlimited for a public repository: 4 processors, 16 GB. GitHub's documents speak of hardware acceleration on Linux | One trial job must show that it works with QEMU. Shared machines give noisy times: good for pass and fail, weak for published numbers | research-2, hosting, checker's added facts |
| B. The owner's own PC as test machine | Free. One named machine gives clean numbers | Virtualization must be switched on. Any code that is pushed runs on that PC, also code that an agent pushed, so the test program belongs in its own virtual machine or on a spare PC without passwords or private files | research-2, hosting, finding 6 and checker's remark 5 |
| C. A rented server with virtualization | Nothing at home is touched | Money every month. Not every provider passes virtualization on: AWS does on listed Intel types, Hetzner Cloud does not by third-party reports | research-2, Linux programs, finding 9 |
| D. Buy one named Intel PC now | Clean numbers, and the same model can be the first real PC of stage 4. The research says: choose and buy that machine early | Money now, before anyone knows whether stage 4 will start | SlopOS found three kernel bugs on its real laptop that the emulator had rarely shown (research.md, real PC, findings 2 and 3) |

**If nothing is decided:** Tests stay in emulation. The Linux baselines can be published. No number about Pilot OS can.

**Needed by:** workflow N1, right after version 1 passes.

## 6. Keys for real model services?

**The question:** May the tests use real API keys for model services, for which services, and with what spending limit?

**What is known:** The research had no keys. Every result with agents used a test model server. Still unproven through a door: prompt caching, images, long replies and rate limits (research-2, any AI, open questions). Anthropic's rules allow an owner to use their own API key in their own environment. They forbid a product to collect or pass on sign-in tokens of subscriptions. The rules of OpenAI and Google were not read (any AI, checker's added facts).

**How a key is given:** only through the secure form of the coding tool. The form stores the key where the agents cannot read it, and the tool adds it to requests on their way out. Never in a chat. A key that was ever typed into a chat is withdrawn and replaced by a new one with the narrowest rights.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. No real keys | No cost, no risk | The release may only say "tested with a test model server" | All research tests so far |
| B. Keys for one service first | A first real proof for little money | The other formats stay unproven | none found |
| C. Keys for Anthropic, OpenAI and Google, each with a low spending limit, withdrawn after the tests | Tests P1 to P3 can pass. The public list names real services | Some money for model use. Three accounts to look after | The gateway guide of Claude Code describes this kind of set-up (any AI, finding 6) |
| D. As C, and later the key is typed into Pilot OS's own screen | Proves the whole promise: the key lies below root | Only after the encryption library has been reviewed or replaced: its makers write "DO NOT USE THIS IN PRODUCTION" (first-version, 13.3; README of the library, opened 24 December 2026) | none found |

With B and C the real key never enters Pilot OS: a relay on the host adds it outside QEMU, and Pilot OS holds a stand-in (road.md, Q5). The same rule holds for users of the first public release: until the library is reviewed or replaced, they use the relay too, and their key lies on their own computer, not below root.

**If nothing is decided:** Option A.

**Needed by:** test R4 in stage 2.

**Lawyer:** for decision 14. For the owner's own keys in tests the research found no need at Anthropic. The terms of OpenAI and Google were not read.

## 7. A break-in prize: how large, which rules?

**The question:** Does the project offer a prize to whoever breaks through the floor, how much, and under which rules?

**What the research found** (research-2, companies, finding 12 and checker's remarks): Projects of this size were noticed through things others could check, and a standing prize is one of them. The MirageOS team kept 10 bitcoin, lent by its host, behind a small server from 2015 to 2018. By its own count there were more than 150,000 connection attempts, and nobody took the money. Google offers 250,000 dollars for a full escape from its test machine. curl ended its paid programme in January 2026 because of low-quality AI-written reports. So a prize should pay only for a break-in that proves itself. An unclaimed prize shows that nobody collected it. It does not show that the system is safe, and an expert will say that a small prize and few skilled attackers prove little. The size, the rules and the number of real attempts must always be said.

**Four facts from the plan:** The challenge needs a server that the project runs, because in a copy on the attacker's own computer the secret is not secret. That server must have hardware virtualization and costs money each month. Somebody must operate it: it is a public machine that runs attackers' code, and it stores visitors' addresses, which needs a privacy note. And the secret lies in the memory of QEMU, the program that runs Pilot OS there: whoever breaks QEMU or the server reads it without breaking Pilot OS. The rules must say what such a break earns. With option D it takes the money at once. road.md, stage 3, has a first draft of the rules.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. No challenge yet | No cost, no duty | One of the ways the research found to be noticed and believed is not used | none |
| B. A challenge without money: public rules, open counts, a list of thanks | Cheap. The counts can be published | Fewer skilled attackers come | none found |
| C. A fixed sum, paid for the secret value only | A clear, self-proving rule. No judging of reports | The sum must be there when someone wins. Tax and law of prizes | Google's fixed sums for its test machine |
| D. The secret is the key to the money itself | Nobody has to be trusted to pay. It pays itself | If there is a hole, the money is gone at once, without a report | MirageOS, 10 bitcoin, 2015 to 2018 |

**If nothing is decided:** No challenge. The release says: "no outside attack test yet".

**Needed by:** stage 3. Earlier if the challenge should open on the release day.

**Lawyer:** for C and D, yes: prize rules, payment and tax.

## 8. Dated notes of the owner's own design decisions?

**The question:** Does the owner keep a dated record, in their own words, of what they decided and thought of?

**Why the research says it matters when AI agents write most of the code:**

- Copyright protects the human parts only. A record shows which parts are human: the design choices, the order, the rules. A court in Beijing rejected a claim in 2025 because the records of how the work was made were missing (research-2, companies, finding 8).
- A patent needs a human who personally formed the idea. An AI cannot be named (finding 9). The research suggests dated notes in the owner's own words; what counts as proof, a lawyer says.
- Buyers and investors ask the seller to promise that they own the core of the project and that its history is clean (finding 8).
- The maker of the AI tool hands its rights in the output to the user, "if any". It does not promise that such rights exist (checker's added facts).

What the research suggests: a dated decision log in the owner's own words, saved prompts and agent sessions, and notes on what was changed by hand. This file gives no advice of its own.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. No notes | No work | If the session history is lost, nothing shows what the owner decided | the Beijing case |
| B. A private log, kept by the owner outside the public repository, plus saved sessions | Proof without making anything public | A few minutes for each decision. It must be kept safe | none found |
| C. A public log in the repository, decisions only | Others can see how the project is led | Whatever is written there is public for good, and it is a publication (decision 10) | none found |
| D. B and C: a short public log and full private records | Both | The most work | none found |

**If nothing is decided:** The only record is the history of the coding sessions, as long as it is kept.

**Needed by:** now. It costs least on the day a decision is taken.

## 9. A second copy of the repository?

**The question:** Where does a second full copy of the project live, in case the main one is lost or locked?

**What the research found** (research-2, hosting): Free plans change often. A full copy on the owner's own computer "is a must". A bundle file (one file with the whole Git history) restored every commit, branch and tag in a test, but it holds only Git data, not issues or release files. Codeberg and SourceHut, by reports, refuse projects written mostly with AI tools. Bitbucket deletes free work spaces that stay unused. GitLab.com is free, allows AI-written code, and may ask for a phone number or a payment card when an account is made; copies must be pushed to it, because pulling them in by itself is a paid feature.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. None | No work | If the GitHub account is locked or lost, so is the project, unless a copy exists somewhere else | none |
| B. On the owner's own computer: a clone, and one bundle file a week on a second disk | Free. It depends on no company | It must really be done every week | GitLab's own documents give the same advice |
| C. GitLab.com as a second host, pushed there from the owner's computer or by a GitHub job | A second public home that can take over. It can also be the second download place that the first public release needs (road.md, test R7), within GitLab's rules against using it mainly to hand out files (research-2, hosting, finding 7) | One more account, perhaps with a phone or card check | Ghostty moved its main home away from GitHub in 2026 and kept a read-only copy there |
| D. B and C | The safest | The most upkeep | none found |

**If nothing is decided:** GitHub holds the only lasting copy that this project knows of, and only of what was pushed. The work folder of the coding sessions is not lasting. There is no second download place, so test R7 of the first public release fails.

**Needed by:** now for the copy; workflow N6 for the download place.

## 10. A patent, yes or no?

**The question:** Does the owner want to try for a patent on one new mechanism before more of the design is public?

**What is public, and since when.** A lawyer must say what each of these means in each country.

- Since 24 December 2026, about 15:00 UTC: the README and both research files. They describe the floor, the record, the door and keys that the agent never holds, in general words.
- design.md and first-version.md, which hold the exact mechanisms, were added to the repository's history on 24 December 2026 at 17:15 UTC. If that commit has been pushed, they are public too. The agent that wrote this could not see that from the work folder; the lead knows.
- Not yet in the repository's history on that evening: the code (boot program, kernel, shared parts, floor programs, tools), this folder `docs/next` with the plans for world copies, the model door and the Linux guest, and the build notes. They describe the same mechanisms and more. Holding back two files and pushing the rest would publish them anyway.

**What the research found** (research-2, companies, finding 9): Only a person who formed the full idea can be the inventor. The United States gives an inventor 12 months after their own publication; European law has no such general period, so publishing first ends the chance there. These two rules were not checked again at the source. A first, informal United States filing costs 65 to 325 dollars in fees. A full one with a lawyer costs roughly 8,000 to 20,000 dollars. Most of the broad ideas in this design were published by others before: Qubes OS, Airlock, Kairos, lumen-os, NVIDIA OpenShell. So only one exact new mechanism could count. The research found no case in this field where a patent brought a partner. Under Apache-2.0 every user gets a licence to the owner's patents for the published code (decision 1).

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. No patent. Publish everything | Free. Once public, others cannot patent it either | The chance of a patent on what is published, in Europe at once | The research's own words: publishing the design early costs nothing and stops others from patenting it |
| B. Hold back everything that is not yet public and speak to a patent lawyer first | Keeps open what is not yet public. It cannot bring back what already is | Time: the lead pushes nothing new. Money for the lawyer. Meanwhile the unpublished work has no lasting copy unless one is kept that is not public (decision 9): the work folder of the coding sessions is not lasting | none found |
| C. File a first, informal United States application, then publish | A date is on record for one year | Fees and a lawyer. Within the year a full filing must follow or the date is lost | none found |

**If nothing is decided:** The lead pushes nothing that is not yet public for 7 days after the owner has seen this decision, and keeps a copy that is not public meanwhile. After that everything is pushed, which is option A. The 7 days are a proposal. Pushing cannot be undone, so it is not what happens on the first day.

**Needed by:** before the next push.

**Lawyer:** for B and C, a patent lawyer.

## 11. What may cost money, and in which order?

**The question:** Which paid things are allowed, and which comes first?

**Prices the research found.** Nobody matched them to where the owner lives.

| Thing | Price found | Source |
|---|---|---|
| A review of the floor by an outside body | 74,000 dollars on average in one programme; one quote fell from 143,000 to 71,000. No price for a single reviewer was found | research-2, companies, finding 14 |
| A prize | any size | decision 7 |
| Rented computers | 5 to 13 US cents per processor-hour at services for agents; a plain server was not priced | companies, finding 2 |
| A company in the United States | about 500 dollars once, about 100 a year, plus a state tax | companies, finding 14 |
| A United States trade mark | 350 dollars per class; an applicant who lives outside the United States needs a lawyer licensed there | companies, finding 14 and checker's added facts |
| A patent | 65 to 325 dollars for a first filing; roughly 8,000 to 20,000 for a full one | companies, finding 9 |
| Test PCs | not researched | |

Money that may come in: NLnet gives 5,000 to 50,000 euros for human work such as a written threat model, tests or a review, and nothing for work that AI generated; third-party lists give 3 January 2027 as its next date. GitHub's fund gives 10,000 dollars to projects that can show use; it asks that applicants live in a region that GitHub Sponsors supports and for "demonstrated community traction and adoption". Funds for AI safety covered this topic in 2026; their calls open and close (companies, finding 10). Two conditions may shut this project out and must be asked before planning on a grant: a post of NLnet is reported to say that work mostly made by AI is not eligible (not checked at the source), and the research's own open question is whether any fund pays for a project whose code is mostly written by agents.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Nothing | No risk | No outside review, no prize, no own test machine. The public status stays "not checked" | Redox raised 17,000 dollars from its community in 2025 and spends more than it gets |
| B. Small things first: a test computer or server, a small prize | Speed numbers and a challenge become possible | Some money, with no promise of return | MirageOS's prize was lent by its host |
| C. A grant pays the review | The largest cost is carried by someone else | Time for the request. A grant body may ask for a legal body (decision 3). It pays human work only | Redox got 50,000 and 11,500 euros from NLnet |
| D. Money from investors | People can be paid and the work goes faster | A part of the ownership, and the freedom to stay small. Companies with one founder got about 15% of the money in priced rounds in 2024, by one count | NanoCo raised 12 million dollars after about 29,000 stars and 250,000 downloads |

**If nothing is decided:** Option A. The plan then uses GitHub's free test machines if one trial job shows that they work, no prize and no review. Without a review stage 3 of road.md cannot pass, so the road ends there, and the owner chooses among the four paths named in that stage.

**Needed by:** stage 2 for the test computer (decision 5). Stage 3 for the review.

## 12. A second person: who, and for what first?

**The question:** When does a second person join, and in which role?

**What the research found** (research-2, companies, finding 11): One owner with agents can build the system but cannot alone make others trust it. The checks that companies use do not count a review by AI as a review. A second person is needed at four points: before a security claim is believed; as the second security contact for signed start; before a company or a foundation takes the project in; and for most investor money. The first person to find is a kernel or security reviewer, also part-time or paid per review. Until then, the research says, write down who can release and run the project if the owner cannot.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Nobody for now | Nothing to arrange | No security wording beyond "not checked". Stage 3 cannot pass (test V1) | none |
| B. A reviewer, paid per review | The first trust from outside, for the least money | Money per review | OSTIF, a non-profit, arranges such reviews for open-source projects (companies, finding 14) |
| C. A second maintainer who also holds the keys | The project lives on if the owner cannot work. Foundations and companies ask for it | Shared control of releases and accounts | A badge of the Open Source Security Foundation asks for two people who could carry on |
| D. A co-founder | Helps with investors: by one count, companies with one founder were over a third of new companies but got about 15% of the money in priced rounds in 2024 and 20% of the rounds in 2025 | A share of the project | NanoCo was founded by two people |

**If nothing is decided:** Option A. Then test V1 cannot pass, stage 3 ends as "not reviewed", and the first real PC is not started (road.md, stage 3).

**Needed by:** stage 3 for the review. Stage 6 for signed start.

## 13. How are users counted?

**The question:** How does the project learn how many people really use the release, and what number is enough?

**Why it is the owner's:** Pilot OS promises that nothing leaves against the rules. A count that the system sends home touches that promise. The research says: count downloads and named users, not stars, because stars can be bought (research-2, companies, checker's added facts).

**The number today:** design.md sets 25 people who use it weekly for four weeks. road.md adds talks with 10 to 20 people and a fair comparison with Linux (tests D1 to D3), and says what happens if they fail.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Nothing is sent. Count downloads, and ask people | The promise stays untouched. GitHub gives a download count for every release file (its API description, opened 24 December 2026) | A download is not a user. Weekly use is known only from people who say so | The research's own advice: publish the image, count installs, ask 10 to 20 people |
| B. A weekly count that each user must switch on. It goes through the door, so it stands in the user's own record with its exact bytes | A real weekly number. Everyone can see what is sent | A small server. A privacy note, read by a lawyer. Some will not switch it on | none found |
| C. Named testers who sign up and report each week | Real people to talk to. No data flows by itself | Fewer people. Work to keep in touch | CNCF asks for 5 to 7 adopters who agree to be asked |

**If nothing is decided:** Option A, with the number 25. With option A the count of weekly users cannot be checked by anyone, so test D1 is then not a gate: the raw download counts are published, and the talks of D2 and the comparison of D3 decide (road.md, stage 3).

**Needed by:** the first public release.

**Lawyer:** for B, a privacy check.

## 14. Agent programs inside the image?

**The question:** Does the download already contain agent programs of other makers, with ready-made settings, or do users install them?

**What the research found** (research-2, any AI, checker's added facts): Anthropic's rules say that a product which has Claude Code installed or runs it must agree to its commercial terms; the program must not be changed; no sign-in way built into it may be removed or limited; and a product must not collect or pass on sign-in tokens of subscriptions. A product may say in plain text that it runs Claude Code, but not in a way that suggests Anthropic built or approves it. The rules of OpenAI and Google were not read.

| Option | Gains | Gives up | Real example |
|---|---|---|---|
| A. Nothing of other makers is inside. The user installs the agent program inside Pilot OS | Fewer questions about other makers' terms, not none: we still run these programs in our tests and publish set-up steps and options for them | A few more minutes before the first run | The tests of the research downloaded each program from its public package store |
| B. Open-source agent programs inside, after a check of each licence | A first run without installing anything | The licence texts must be shipped. The programs must be kept up to date | OpenHands is MIT (research-2, companies, finding 3) |
| C. Makers' own programs inside, with ready-made settings | The shortest way to a first run with the most used agents | Agreeing to each maker's terms first | Docker's sandbox tool names Claude Code, Codex and others |

**If nothing is decided:** Option A.

**Needed by:** the first public release.

**Lawyer:** for A before set-up steps for a named agent program are published; for B and C before shipping. Only Anthropic's terms were read; OpenAI's and Google's were not.

## Decisions 15 to 30: choices inside the design

The plan files found these while they were written and checked. Each plan works with the answer under "if nothing is decided", so none of them blocks the build today.

### 15. When the trusted lines run out, which wish gives way first?

**What is fixed:** the protected layer may have at most 12,000 lines of our own code, with a limit for each of its parts. That is a decision already taken, and the plans do not ask to change it.

**What is known:** the plans together ask for about 6,000 to 9,000 more trusted lines, by their authors' estimates (road.md, question Q3). Nobody knows yet how many lines version 1 leaves free; workflow N0b counts. The kernel part alone is asked for more than its whole limit. So not every wish can be built.

| Option | Gains | Gives up |
|---|---|---|
| A. The plan's order: hardware speed; the model door; going back from memory and world copies; AVX; faster Linux calls; several processors; files from disk; the Linux guest; a graphics card for the guest | An agent can work inside and copies exist early. What costs few lines and makes programs run comes first | By today's estimates there is no Linux guest, so no Docker with all features |
| B. The Linux guest before several processors and files from disk | Docker and other software that needs a real Linux kernel, on PCs with an Intel processor | Pilot OS stays on one processor, and all files of a world stay in memory |
| C. No world copies; the lines go to the guest and to processors | The same as B, and more | The one place where the plan aims for a large speed gain |
| D. Take the limit up again | Everything can be tried | This reopens a fixed decision. The public sentence "at most 12,000 lines" changes, and with it the promise that the layer stays small enough to check |

**If nothing is decided:** option A.

**Needed by:** when N0b has counted, after version 1.

### 16. The name of the end goal

design.md calls its last stage "Rival of Linux" with the pass rule "companies pay for it", and the README says "competing with Linux". road.md proposes "A base for others": a company's product runs on it, or companies pay. The research found no new system since 2015 that took the place of Linux or Windows (road.md, section 5). **If nothing is decided:** design.md's own words stay in design.md and the README; road.md says "the end goal". **Needed by:** when those files are changed.

### 17. Approval by phone

design.md has "approve by phone" in its stage 2. road.md has it in no stage: no finding of the research asks for it, and people approve 93% to 97% of prompts anyway (research-2, any AI, finding 13). Version 1 leaves room for it (first-version, 18.2). Options: (A) drop it; (B) name a later stage for it, for example after the first real PC; (C) keep it in the first public release, which adds work and trusted lines that nobody has estimated. **If nothing is decided:** it is in no stage. **Needed by:** when design.md is changed.

### 18. Trial copies in memory only?

A trial copy is a copy of a world that the agent makes to try something (speed.md, section 2). As planned it lives in memory only. After a power cut it is gone, and its parent is at its last saved moment. Keeping it later costs the disk work then: about 4 to 6 s for each GiB it changed (estimate). The other way is to save every step of every copy to disk as for a normal world: nothing is lost in a power cut, but every step of every copy pays the disk time, and 100 copies write 100 times. **If nothing is decided:** memory only, and the release says so. **Needed by:** workflow N4.

### 19. One processor in the first public release?

Version 1 uses one processor. Linux uses all of them, so parallel builds and test suites take up to as many times longer here as the PC has processors. The table of results shows that loss. Several processors need 500 to 900 trusted lines (estimate) and much work. Options: (A) release with one processor and show the loss; (B) wait with the release until worlds run on several processors. **If nothing is decided:** A. **Needed by:** workflow N4.

### 20. Timer moments on disk every 60 s?

Version 1 saves a running world every 10 s. During a long install or build each save costs time. With world copies a moment can be held in memory every 10 s and written to disk every 60 s. A power cut would then lose up to a minute of a running step in place of 10 s. Row B12 of the benchmark measures the cost first. **If nothing is decided:** every 10 s, as in version 1. **Needed by:** workflow N4.

### 21. What does `fsync` mean by default?

A program calls `fsync` to say "make this file safe on disk now". In Pilot OS the unit of safety is the moment: after a power cut the whole world comes back at its last saved moment, files and running programs together. So no program inside ever sees its saved data gone while it kept running. What can be lost is the time since the last moment. Every extra save writes one block into the record, and the record of version 1 cannot grow (linux-programs.md, 3.5).

| Option | A power cut loses | Cost |
|---|---|---|
| A. Nothing extra | up to 10 s of the world, also after `fsync` | none |
| B. A save within a second | about 1 s | up to about 350 MB of record a day under a busy database (own sum) |
| C. The call waits for the save | nothing that was synced | a database gets at most about one commit per second |

**If nothing is decided:** A, per world; B and C can be switched on for a world. The limits page says it in plain words. **Needed by:** workflow N2.

### 22. The Linux guest before the first real PC?

The first steps of the guest (H0 to H3 of linux-programs.md) need only a Linux machine with KVM, not a real PC. Building them earlier brings Docker sooner. It takes trusted lines and work from the proof stage, and by today's estimates the lines are not there (decision 15). **If nothing is decided:** after the first real PC, as road.md orders. **Needed by:** when stage 3 has passed.

### 23. May we write GPL code of our own, as an exception?

Rule 2 of first-version.md says: write everything so that it can be released as MIT or Apache-2.0. One later trial would need a small change inside Linux's own code, which can only be GPL-2.0: running "User-Mode Linux", a Linux kernel built as an ordinary program, on our own interface (linux-programs.md, section 6). It would be a separate program and never part of the protected layer. **If nothing is decided:** no; that branch of the trial is not run. **Needed by:** the User-Mode Linux trial, which comes late. **Lawyer:** with the question of the guest's GPL parts.

### 24. gVisor's kernel as a "wide mode"

If the trial with gVisor's kernel ends with yes (linux-programs.md, section 4), it becomes a second way to run programs inside a world: more programs run, each call is slower, and one more large program of another maker must be carried along with every release. Options: (A) inside the image, named in public as "gVisor's kernel inside a world"; (B) a separate download; (C) not offered. **If nothing is decided:** B. **Needed by:** only after a yes in the trial.

### 25. How long is the text of model requests kept?

Every request of an agent to its model passes the door. Its text is private, and the disk is not encrypted before stage 4. It is also the only proof of what an agent sent to a model service. Options: (A) as long as there is room; (B) a number of days; (C) dropped when the call has ended. "Not at all" is not possible: the text is on the disk while the call runs, and the address and the headers of each call always stay in the record (any-ai.md, DP8). **If nothing is decided:** A. **Needed by:** workflow N3.

### 26. The first limits of a new model place

Every model call costs money at the model service. The door counts calls and bytes, not money, and the example limits in the plan could mean hundreds of dollars a day at list prices (any-ai.md, DP7). The only money limit is a spending cap set at the service itself. **If nothing is decided:** a new model place is closed, with 0 calls and 0 bytes, until numbers are set on the screen. **Needed by:** workflow N3.

### 27. May a world hold a subscription sign-in?

Some agent programs can sign in to their maker's paid plan in place of an API key. That sign-in then lies in a file inside the world: root in the world can read it, every saved moment holds it, and a copy of the world holds it too. The maker's terms set rules for products that handle such sign-ins; Anthropic's were read, OpenAI's and Google's were not (any-ai.md, 4.6 and 4.7). **If nothing is decided:** no; only API keys. **Needed by:** step VB3 of any-ai.md. **Lawyer:** yes, before a yes.

### 28. Other people's programs in the release image

The first public release needs git, Python, a C compiler and many more Linux programs inside a world. Many of them are under GPL licences, which ask whoever passes them on to pass on the licence text and the source too (linux-programs.md, 2.1).

| Option | Gains | Gives up |
|---|---|---|
| A. We ship them as a second download, with all licence texts and the sources | The user starts at once. Everyone gets the same bytes | The duties of someone who hands out GPL programs; several GB at a second download place; a lawyer reads it first |
| B. The user's computer fetches the pinned packages from their maker's own servers and builds the world from them, with our tool | We hand out a list, not the programs | The first start takes longer and needs the internet. The makers' servers must keep those versions; that was not checked |

**If nothing is decided:** B. **Needed by:** workflow N6. **Lawyer:** yes.

### 30. The new wording of design.md and the README

design.md and the README are the owner's texts. The plans found sentences in them that the evidence does not carry, for example "Yes. npm runs unchanged", "Any AI that speaks MCP can connect" and "can use them but never sees them". changes-to-v1.md, requests CH-20 to CH-26, has a new text for each, ready to paste. Nothing is changed until the owner agrees. **If nothing is decided:** the present text stays, and the first public release cannot pass its claims check (road.md, test R10). **Needed by:** before those files are pushed again; at the latest the first public release.

## Later decisions

They are not due before stage 3 has passed. Each will get its own page then.

- How the project earns money: a hosted service, hardware with a partner, paid support, or grants. A system given away as a download does not pay for itself (research-2, companies, finding 5). The licence (decision 1) already fixes which of these stay open.
- Whether an Arm version is built (decision 4, option C).
- Which PC model comes first (stage 4).
- Whether a foundation takes the project (decision 3, option C).
- If the proof stage fails: which of four paths to take (road.md, stage 3): keep one job only; put the work into the plug-in; publish and pause; or end.
