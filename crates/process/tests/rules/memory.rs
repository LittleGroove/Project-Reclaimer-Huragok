//! A server's memory, as the watchdog's memory case reads it: its whole process tree (decided 4
//! December 2026; the Python version's `servers/test_backends.py::
//! test_a_servers_memory_counts_its_whole_tree_as_task_manager_does`).

use process::ProcessTable;

use crate::harness::{Folder, backend, started, wait_for, worker_pid};

#[test]
fn a_servers_memory_counts_its_whole_tree_as_task_manager_does() {
    let folder = Folder::new("memory-tree");
    let backend = backend();
    let (server, _ends) = started(&backend, &folder);
    let pid = server.process().pid;
    let worker = worker_pid(&folder);
    wait_for("its worker in its tree", || ProcessTable::read().tree(pid).contains(&worker));
    // One look: the server's tree is the program and its worker, each using some
    let table = ProcessTable::with_memory();
    let whole = table.tree_memory_mb(pid).expect("measured");
    let alone = table.tree_memory_mb(worker).expect("its worker measured");
    assert!(alone > 0.0, "{alone} MB");
    assert!(whole > alone, "the program and its worker ({whole} MB) are more than the worker alone ({alone} MB)");
    // Read without memory, or a process that isn't running: nothing to say, never a 0 a case could read as small
    assert_eq!(ProcessTable::read().tree_memory_mb(pid), None);
    assert_eq!(table.tree_memory_mb(u32::MAX - 7), None);
}
