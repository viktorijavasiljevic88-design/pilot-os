//! worldhost: the workbench of contract section 15.4.
//!
//! A tool for ordinary Linux, never part of Pilot OS. It runs one world: the
//! real bare `worldsys` file as a traced process whose memory is the world,
//! and one more traced process for every space. It plays our kernel (the nine
//! kernel calls a world has), history (a moment taken and put back) and the
//! door (HELLO, PLACES, CALL, DONE) for it. So real Linux programs run on the
//! world kernel today, long before our own kernel can carry a world.
//!
//! | Module    | What                                                        |
//! |-----------|-------------------------------------------------------------|
//! | `first`   | the first moment of a world (8.1); no system calls, reusable |
//! | `tree`    | reads a folder of the host as a seed                        |
//! | `msg`     | builds and reads the messages of section 11                 |
//! | `wire`    | one queue of a wire, with the size of section 6             |
//! | `tables`  | counts the page-table frames of a space (5.4)               |
//! | `sys`     | child processes under ptrace                                |
//! | `host`    | the world and its kernel calls (section 7)                  |
//! | `door`    | the door's side of the world's wire (sections 8 and 11)     |
//! | `asks`    | requests of the world, and the test servers behind them     |
//! | `report`  | one line of JSON per event, for the tests                   |
//! | `run`     | the loop that joins them                                    |

pub mod asks;
pub mod door;
pub mod first;
pub mod host;
pub mod msg;
pub mod report;
pub mod run;
pub mod sys;
pub mod tables;
pub mod tree;
pub mod wire;
