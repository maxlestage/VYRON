//! What is told of a project, and to whom. The window itself is tried against
//! a real server, in the tests of `vyron-server`: nothing of the desktop may
//! need one.

use super::{same_remote, without_who};

#[test]
fn two_people_have_the_same_project_by_two_addresses() {
    let one = "https://example.com/nora/shop";
    for same in [
        "https://example.com/nora/shop.git",
        "https://ada:secret@Example.com/nora/shop/",
        "git@example.com:nora/shop.git",
        "ssh://git@example.com:22/nora/shop",
        "http://example.com:3000/Nora/shop",
    ] {
        assert!(same_remote(one, same), "{same}");
        assert!(same_remote(same, one), "{same}");
    }
    for other in [
        "https://example.com/nora/shop-two",
        "https://example.org/nora/shop",
        "git@example.com:ada/shop.git",
        "",
    ] {
        assert!(!same_remote(one, other), "{other}");
    }
}

#[test]
fn a_server_is_not_told_who_opens_the_project() {
    let told = |remote: &str| without_who(remote);
    assert_eq!(
        told("https://nora:secret@example.com/nora/shop").as_deref(),
        Some("https://example.com/nora/shop")
    );
    assert_eq!(
        told("https://x@y@example.com:8443/shop").as_deref(),
        Some("https://example.com:8443/shop")
    );
    // The name before `@` is that of the way in, the same for everybody.
    let ssh = "git@example.com:nora/shop.git";
    assert_eq!(told(ssh).as_deref(), Some(ssh));
    // A folder of this computer says something of it, and nothing to others.
    assert_eq!(told("/home/nora/shop.git"), None);
    assert_eq!(told("file:///home/nora/shop.git"), None);
}
