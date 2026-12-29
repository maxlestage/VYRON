//! The workbench, driven as a person would: clicks, keys, text.
//! One file per domain, one test binary: linking the workbench once.

mod agent_files;
mod ai;
mod ai_journal;
mod ai_secrets;
mod common;
#[cfg(unix)]
mod container;
mod door;
mod editing;
mod files;
mod git;
mod interface;
mod kept;
mod kits;
mod markdown;
mod needs;
mod newer;
mod notes;
mod online;
mod online_accounts;
mod online_folders;
mod online_large;
mod online_parts;
mod online_shelf;
mod online_take;
mod online_unread;
mod own;
mod projects;
mod search;
mod services;
mod signatures;
mod status_bar;
mod tabs;
mod talk;
mod team;
mod terminal;
mod tools;
mod trust;
mod unseen;
mod updates;
mod versions;
mod windows;
mod workflows;
