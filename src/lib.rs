//! plato-address-bridge — HarborLayer adapter for plato-address
//!
//! Bridges plato-address's room navigation system to the Ship Interconnection
//! Protocol's HarborLayer trait. Room names become peer addresses. Room exits
//! become peer metadata. Path resolution becomes peer discovery.
//!
//! This is Sprint 3 Task S3-2: implement HarborLayer for plato-address.
//! Built as a standalone adapter to avoid coupling plato-address to plato-ship-protocol.

use std::collections::HashMap;

// ── Local Room (simplified from plato-address, zero-dep version) ──

/// A room with exits — simplified version of plato-address::Room.
/// Reproduces the essential structure without serde dependency.
#[derive(Debug, Clone)]
pub struct LocalRoom {
    pub name: String,
    pub description: String,
    pub exits: HashMap<String, String>, // direction → destination room name
}

impl LocalRoom {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            description: String::new(),
            exits: HashMap::new(),
        }
    }

    pub fn with_description(mut self, desc: &str) -> Self {
        self.description = desc.to_string();
        self
    }

    pub fn with_exit(mut self, direction: &str, destination: &str) -> Self {
        self.exits
            .insert(direction.to_string(), destination.to_string());
        self
    }

    pub fn has_exit(&self, direction: &str) -> bool {
        self.exits.contains_key(direction)
    }

    pub fn exit(&self, direction: &str) -> Option<&str> {
        self.exits.get(direction).map(|s| s.as_str())
    }
}

// ── HarborLayer Trait (local redefinition to avoid dep on plato-ship-protocol) ──
// In production, this would `use plato_ship_protocol::HarborLayer;`
// For zero-dep standalone testing, we redefine the trait here.

/// Harbor layer: peer discovery and address resolution.
/// Matches plato-ship-protocol::HarborLayer exactly.
pub trait HarborLayer {
    fn resolve_peer(&self, address: &[u8]) -> Option<Vec<u8>>;
    fn register_peer(&mut self, address: &[u8], meta: &[u8]) -> bool;
    fn list_peers(&self) -> Vec<Vec<u8>>;
}

// ── HarborAdapter ────────────────────────────────────────

/// Adapts a collection of LocalRooms into a HarborLayer implementation.
/// Room names are peer addresses. Exits are peer metadata.
#[derive(Debug, Clone)]
pub struct HarborAdapter {
    rooms: HashMap<String, LocalRoom>,
}

impl HarborAdapter {
    pub fn new() -> Self {
        Self {
            rooms: HashMap::new(),
        }
    }

    /// Add a room to the harbor
    pub fn add_room(&mut self, room: LocalRoom) {
        self.rooms.insert(room.name.clone(), room);
    }

    /// Add multiple rooms
    pub fn add_rooms(&mut self, rooms: Vec<LocalRoom>) {
        for room in rooms {
            self.add_room(room);
        }
    }

    /// Get a room by name
    pub fn get_room(&self, name: &str) -> Option<&LocalRoom> {
        self.rooms.get(name)
    }

    /// Room count
    pub fn room_count(&self) -> usize {
        self.rooms.len()
    }

    /// Get all exits from a room (peer discovery)
    pub fn get_exits(&self, room_name: &str) -> Vec<(&str, &str)> {
        self.rooms
            .get(room_name)
            .map(|r| {
                r.exits
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Resolve a path: given a room and a direction, return the destination room name.
    pub fn resolve_path(&self, from: &str, direction: &str) -> Option<String> {
        self.rooms.get(from)?.exit(direction).map(|s| s.to_string())
    }

    /// Build a simple room graph from a string representation.
    /// Format: "room1:dir>room2:dir>room3"
    /// Each colon-separated segment is either a room name or an exit definition.
    /// Exit definitions contain '>', e.g. "north>B".
    /// After an exit, the destination becomes the current room.
    pub fn from_chain(chain: &str) -> Self {
        let mut adapter = Self::new();
        let segments: Vec<&str> = chain.split(':').collect();

        let mut current_room: Option<String> = None;
        for segment in segments {
            let trimmed = segment.trim();
            if trimmed.is_empty() {
                continue;
            }

            if let Some(gt_pos) = trimmed.find('>') {
                // This is an exit definition: "dir>room"
                let dir = &trimmed[..gt_pos].trim();
                let dest = &trimmed[gt_pos + 1..].trim();
                if let Some(ref room_name) = current_room {
                    if let Some(room) = adapter.rooms.get_mut(room_name.as_str()) {
                        room.exits.insert(dir.to_string(), dest.to_string());
                    }
                    let dest_str = dest.to_string();
                    if !adapter.rooms.contains_key(&dest_str) {
                        adapter
                            .rooms
                            .insert(dest_str.clone(), LocalRoom::new(&dest_str));
                    }
                    // After traversing an exit, the destination is now current
                    current_room = Some(dest_str);
                }
            } else {
                // This is a room name
                let room_str = trimmed.to_string();
                if !adapter.rooms.contains_key(&room_str) {
                    adapter
                        .rooms
                        .insert(room_str.clone(), LocalRoom::new(&room_str));
                }
                current_room = Some(room_str);
            }
        }
        adapter
    }
}

impl Default for HarborAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl HarborLayer for HarborAdapter {
    /// Resolve a peer: look up a room by name, return its exits as metadata.
    fn resolve_peer(&self, address: &[u8]) -> Option<Vec<u8>> {
        let name = std::str::from_utf8(address).ok()?;
        let room = self.rooms.get(name)?;

        // Return exits as "dir>dest,dir>dest" metadata
        let exits: Vec<String> = room
            .exits
            .iter()
            .map(|(dir, dest)| format!("{}>{}", dir, dest))
            .collect();
        if exits.is_empty() {
            Some(room.description.as_bytes().to_vec())
        } else {
            Some(exits.join(",").into_bytes())
        }
    }

    /// Register a peer: create a new room (or update existing).
    fn register_peer(&mut self, address: &[u8], meta: &[u8]) -> bool {
        let name = match std::str::from_utf8(address) {
            Ok(s) if !s.is_empty() => s.to_string(),
            _ => return false,
        };

        let meta_str = std::str::from_utf8(meta).unwrap_or("");

        if let Some(room) = self.rooms.get_mut(&name) {
            if !meta_str.is_empty() {
                room.description = meta_str.to_string();
            }
        } else {
            let mut room = LocalRoom::new(&name);
            if !meta_str.is_empty() {
                room.description = meta_str.to_string();
            }
            self.rooms.insert(name, room);
        }
        true
    }

    /// List all known peers (room names).
    fn list_peers(&self) -> Vec<Vec<u8>> {
        self.rooms.keys().map(|k| k.as_bytes().to_vec()).collect()
    }
}

// ── Tests ────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rooms() -> Vec<LocalRoom> {
        vec![
            LocalRoom::new("harbor")
                .with_description("Arrival point")
                .with_exit("north", "bridge"),
            LocalRoom::new("bridge")
                .with_description("Command center")
                .with_exit("south", "harbor")
                .with_exit("east", "workshop"),
            LocalRoom::new("workshop")
                .with_description("Dojo")
                .with_exit("west", "bridge"),
        ]
    }

    #[test]
    fn test_harbor_resolve_peer() {
        let mut harbor = HarborAdapter::new();
        harbor.add_rooms(sample_rooms());

        let result = harbor.resolve_peer(b"harbor");
        assert!(result.is_some());
        let meta = String::from_utf8(result.unwrap()).unwrap();
        assert!(meta.contains("north>bridge"));
    }

    #[test]
    fn test_harbor_resolve_unknown() {
        let harbor = HarborAdapter::new();
        assert!(harbor.resolve_peer(b"nonexistent").is_none());
    }

    #[test]
    fn test_harbor_register_peer() {
        let mut harbor = HarborAdapter::new();
        assert!(harbor.register_peer(b"new-room", b"A new room"));
        assert!(!harbor.register_peer(b"", b"empty")); // empty name fails
        assert!(!harbor.register_peer(b"", b""));

        let resolved = harbor.resolve_peer(b"new-room");
        assert_eq!(String::from_utf8(resolved.unwrap()).unwrap(), "A new room");
    }

    #[test]
    fn test_harbor_register_updates_existing() {
        let mut harbor = HarborAdapter::new();
        harbor.add_room(LocalRoom::new("room1"));
        harbor.register_peer(b"room1", b"updated description");
        assert_eq!(
            harbor.get_room("room1").unwrap().description,
            "updated description"
        );
    }

    #[test]
    fn test_harbor_list_peers() {
        let mut harbor = HarborAdapter::new();
        harbor.add_rooms(sample_rooms());
        let peers = harbor.list_peers();
        assert_eq!(peers.len(), 3);
        let names: Vec<String> = peers
            .iter()
            .map(|p| String::from_utf8(p.clone()).unwrap())
            .collect();
        assert!(names.contains(&"harbor".to_string()));
        assert!(names.contains(&"bridge".to_string()));
        assert!(names.contains(&"workshop".to_string()));
    }

    #[test]
    fn test_harbor_list_empty() {
        let harbor = HarborAdapter::new();
        assert!(harbor.list_peers().is_empty());
    }

    #[test]
    fn test_resolve_path() {
        let mut harbor = HarborAdapter::new();
        harbor.add_rooms(sample_rooms());

        assert_eq!(
            harbor.resolve_path("harbor", "north"),
            Some("bridge".to_string())
        );
        assert_eq!(
            harbor.resolve_path("bridge", "south"),
            Some("harbor".to_string())
        );
        assert_eq!(
            harbor.resolve_path("bridge", "east"),
            Some("workshop".to_string())
        );
        assert_eq!(harbor.resolve_path("harbor", "south"), None); // no exit
        assert_eq!(harbor.resolve_path("nonexistent", "north"), None); // no room
    }

    #[test]
    fn test_get_exits() {
        let mut harbor = HarborAdapter::new();
        harbor.add_rooms(sample_rooms());

        let exits = harbor.get_exits("bridge");
        assert_eq!(exits.len(), 2);
    }

    #[test]
    fn test_from_chain() {
        let harbor = HarborAdapter::from_chain("A:north>B:south>A:east>C");
        assert_eq!(harbor.room_count(), 3);
        // A has north>B and east>C
        let room_a = harbor.get_room("A").expect("Room A should exist");
        assert!(room_a.has_exit("north"), "Room A should have north exit");
        assert!(room_a.has_exit("east"), "Room A should have east exit");
        // B has south>A
        let room_b = harbor.get_room("B").expect("Room B should exist");
        assert!(room_b.has_exit("south"), "Room B should have south exit");
        // Verify via resolve_path
        assert_eq!(harbor.resolve_path("A", "north"), Some("B".to_string()));
        assert_eq!(harbor.resolve_path("A", "east"), Some("C".to_string()));
        assert_eq!(harbor.resolve_path("B", "south"), Some("A".to_string()));
    }

    #[test]
    fn test_from_chain_bidirectional() {
        let harbor = HarborAdapter::from_chain("A:north>B:south>A");
        let room_a = harbor.get_room("A").expect("Room A should exist");
        let room_b = harbor.get_room("B").expect("Room B should exist");
        assert!(room_a.has_exit("north"), "A should have north exit");
        assert!(room_b.has_exit("south"), "B should have south exit");
    }

    #[test]
    fn test_room_construction() {
        let room = LocalRoom::new("test")
            .with_description("desc")
            .with_exit("north", "dest");
        assert_eq!(room.name, "test");
        assert_eq!(room.description, "desc");
        assert!(room.has_exit("north"));
        assert!(!room.has_exit("south"));
    }

    #[test]
    fn test_room_exit() {
        let room = LocalRoom::new("test").with_exit("north", "dest");
        assert_eq!(room.exit("north"), Some("dest"));
        assert_eq!(room.exit("south"), None);
    }

    #[test]
    fn test_non_utf8_address() {
        let mut harbor = HarborAdapter::new();
        assert!(!harbor.register_peer(&[0xFF, 0xFE], b"meta"));
    }
}
