//! Network Analyst: topological graph construction with R-tree snapping,
//! admissible A* / Dijkstra shortest paths, full-coordinate edge deduplication
//! for service areas, and origin-destination cost matrices.

use crate::gis::metrics::haversine_distance;
use crate::gis::validate::{coord_xy, validate_finite, validate_positive_finite};
use geo::{ConvexHull, Coord, MultiPoint as GeoMultiPoint};
use geojson::{Feature, FeatureCollection, Value as GeoValue};
use rstar::{primitives::GeomWithData, RTree};
use serde_json::{json, Map, Value as JsonValue};
use std::collections::{BinaryHeap, HashMap, HashSet};

const SNAP_TOLERANCE_DEG: f64 = 1e-4; // ~11 m endpoint snap (city street precision)

#[derive(PartialEq, Clone, Copy)]
struct QueueEntry(f64, NodeKey);
impl Eq for QueueEntry {}
impl Ord for QueueEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}
impl PartialOrd for QueueEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

type NodeKey = (i64, i64);
type DijkstraMaps = (HashMap<NodeKey, f64>, HashMap<NodeKey, NodeKey>);

struct NetworkGraph {
    nodes: HashMap<NodeKey, (f64, f64)>,
    adj: HashMap<NodeKey, Vec<(NodeKey, f64, usize)>>,
    rtree: RTree<GeomWithData<[f64; 2], NodeKey>>,
    edge_count: usize,
}

fn snap_key(lng: f64, lat: f64) -> NodeKey {
    (
        (lng / SNAP_TOLERANCE_DEG).round() as i64,
        (lat / SNAP_TOLERANCE_DEG).round() as i64,
    )
}

impl NetworkGraph {
    fn build(fc: &FeatureCollection) -> Self {
        let mut nodes: HashMap<NodeKey, (f64, f64)> = HashMap::new();
        let mut adj: HashMap<NodeKey, Vec<(NodeKey, f64, usize)>> = HashMap::new();
        let mut edge_count = 0usize;

        for (feature_idx, feature) in fc.features.iter().enumerate() {
            let Some(geom) = &feature.geometry else {
                continue;
            };
            let lines: Vec<&Vec<Vec<f64>>> = match &geom.value {
                GeoValue::LineString(ls) => vec![ls],
                GeoValue::MultiLineString(lss) => lss.iter().collect(),
                _ => continue,
            };
            for line in lines {
                for pair in line.windows(2) {
                    let (Some((ax, ay)), Some((bx, by))) = (coord_xy(&pair[0]), coord_xy(&pair[1]))
                    else {
                        continue;
                    };
                    let ka = snap_key(ax, ay);
                    let kb = snap_key(bx, by);
                    if ka == kb {
                        continue;
                    }
                    let w = haversine_distance(&[ax, ay], &[bx, by]);
                    if !w.is_finite() || w <= 0.0 {
                        continue;
                    }
                    nodes.entry(ka).or_insert((ax, ay));
                    nodes.entry(kb).or_insert((bx, by));
                    adj.entry(ka).or_default().push((kb, w, feature_idx));
                    adj.entry(kb).or_default().push((ka, w, feature_idx));
                    edge_count += 1;
                }
            }
        }

        let rtree = RTree::bulk_load(
            nodes
                .iter()
                .map(|(&key, &(lng, lat))| GeomWithData::new([lng, lat], key))
                .collect(),
        );

        Self {
            nodes,
            adj,
            rtree,
            edge_count,
        }
    }

    /// O(log V) R-tree nearest node lookup verified with exact haversine.
    fn nearest_node(&self, lng: f64, lat: f64) -> Option<NodeKey> {
        self.rtree
            .nearest_neighbor_iter([lng, lat])
            .take(8)
            .min_by(|a, b| {
                let da = haversine_distance(&[lng, lat], a.geom());
                let db = haversine_distance(&[lng, lat], b.geom());
                da.total_cmp(&db)
            })
            .map(|entry| entry.data)
    }

    fn dijkstra(&self, source: NodeKey) -> DijkstraMaps {
        let mut dist: HashMap<NodeKey, f64> = HashMap::new();
        let mut prev: HashMap<NodeKey, NodeKey> = HashMap::new();
        let mut heap = BinaryHeap::new();
        dist.insert(source, 0.0);
        heap.push(std::cmp::Reverse(QueueEntry(0.0, source)));
        while let Some(std::cmp::Reverse(QueueEntry(d, u))) = heap.pop() {
            if d > *dist.get(&u).unwrap_or(&f64::INFINITY) {
                continue;
            }
            if let Some(neighbors) = self.adj.get(&u) {
                for &(v, w, _) in neighbors {
                    let nd = d + w;
                    if nd < *dist.get(&v).unwrap_or(&f64::INFINITY) {
                        dist.insert(v, nd);
                        prev.insert(v, u);
                        heap.push(std::cmp::Reverse(QueueEntry(nd, v)));
                    }
                }
            }
        }
        (dist, prev)
    }
}

fn path_features(
    graph: &NetworkGraph,
    prev: &HashMap<NodeKey, NodeKey>,
    dist: &HashMap<NodeKey, f64>,
    target: NodeKey,
    props: Map<String, JsonValue>,
) -> (Vec<Feature>, f64) {
    let mut chain = vec![target];
    let mut cursor = target;
    while let Some(&p) = prev.get(&cursor) {
        chain.push(p);
        cursor = p;
    }
    chain.reverse();
    let total = *dist.get(&target).unwrap_or(&0.0);

    let mut features = Vec::new();
    for pair in chain.windows(2) {
        let (Some(&su), Some(&sv)) = (graph.nodes.get(&pair[0]), graph.nodes.get(&pair[1])) else {
            continue;
        };
        let mut p = props.clone();
        p.insert(
            "route_leg_m".into(),
            json!((haversine_distance(&[su.0, su.1], &[sv.0, sv.1]) * 10.0).round() / 10.0),
        );
        features.push(Feature {
            bbox: None,
            geometry: Some(geojson::Geometry::new(GeoValue::LineString(vec![
                vec![su.0, su.1],
                vec![sv.0, sv.1],
            ]))),
            id: None,
            properties: Some(p),
            foreign_members: None,
        });
    }
    (features, total)
}

/// Shortest path between two coordinates snapped to the network (`"dijkstra"` or `"astar"`).
pub fn shortest_path(
    fc: &FeatureCollection,
    start_lng: f64,
    start_lat: f64,
    end_lng: f64,
    end_lat: f64,
    algorithm: &str,
) -> Result<(FeatureCollection, JsonValue), String> {
    validate_finite(start_lng, "start_lng")?;
    validate_finite(start_lat, "start_lat")?;
    validate_finite(end_lng, "end_lng")?;
    validate_finite(end_lat, "end_lat")?;

    let algo = match algorithm.trim().to_ascii_lowercase().as_str() {
        "dijkstra" | "" => "dijkstra",
        "astar" | "a*" | "a_star" => "astar",
        other => {
            return Err(format!(
                "unsupported routing algorithm '{other}' (expected 'dijkstra' or 'astar')"
            ))
        }
    };

    let graph = NetworkGraph::build(fc);
    if graph.edge_count == 0 {
        return Err("network layer contains no line geometry".into());
    }
    let Some(source) = graph.nearest_node(start_lng, start_lat) else {
        return Err("no network node near the start coordinate".into());
    };
    let Some(target) = graph.nearest_node(end_lng, end_lat) else {
        return Err("no network node near the end coordinate".into());
    };
    let &(target_lng, target_lat) = graph
        .nodes
        .get(&target)
        .ok_or("snapped target node missing")?;

    // Admissible A* heuristic targets the SNAPPED target node (guarantees optimality).
    let heuristic = |k: NodeKey| -> f64 {
        if algo == "astar" {
            graph
                .nodes
                .get(&k)
                .map(|&(lng, lat)| haversine_distance(&[lng, lat], &[target_lng, target_lat]))
                .unwrap_or(0.0)
        } else {
            0.0
        }
    };

    let mut dist: HashMap<NodeKey, f64> = HashMap::new();
    let mut prev: HashMap<NodeKey, NodeKey> = HashMap::new();
    let mut heap = BinaryHeap::new();
    dist.insert(source, 0.0);
    heap.push(std::cmp::Reverse(QueueEntry(heuristic(source), source)));
    let mut settled = HashSet::new();

    while let Some(std::cmp::Reverse(QueueEntry(_, u))) = heap.pop() {
        if !settled.insert(u) {
            continue;
        }
        if u == target {
            break;
        }
        let du = *dist.get(&u).unwrap_or(&f64::INFINITY);
        if let Some(neighbors) = graph.adj.get(&u) {
            for &(v, w, _) in neighbors {
                let nd = du + w;
                if nd < *dist.get(&v).unwrap_or(&f64::INFINITY) {
                    dist.insert(v, nd);
                    prev.insert(v, u);
                    heap.push(std::cmp::Reverse(QueueEntry(nd + heuristic(v), v)));
                }
            }
        }
    }
    if !settled.contains(&target) {
        return Err("no path exists between the given coordinates".into());
    }

    let mut props = Map::new();
    props.insert("type".into(), json!("Shortest Path"));
    props.insert("algorithm".into(), json!(algo));
    let (features, total_m) = path_features(&graph, &prev, &dist, target, props);
    let total_km = (total_m / 1000.0 * 100.0).round() / 100.0;
    // At 60 km/h (= 1 km/min), travel time in minutes equals total_km!
    let travel_time_min = (total_m / 1000.0 * 100.0).round() / 100.0;

    Ok((
        FeatureCollection {
            bbox: None,
            features,
            foreign_members: None,
        },
        json!({
            "algorithm": algo,
            "total_distance_km": total_km,
            "total_distance_m": (total_m * 10.0).round() / 10.0,
            "network_nodes": graph.nodes.len(),
            "network_edges": graph.edge_count,
            "travel_time_min_at_60kmh": travel_time_min
        }),
    ))
}

/// Service area: all network edges reachable within `max_distance_m`, with
/// full `(NodeKey, NodeKey)` edge deduplication (preserving latitudes!) and
/// accurate `reachable_edges` count.
pub fn service_area(
    fc: &FeatureCollection,
    lng: f64,
    lat: f64,
    max_distance_m: f64,
) -> Result<(FeatureCollection, JsonValue), String> {
    validate_finite(lng, "start_lng")?;
    validate_finite(lat, "start_lat")?;
    let max_distance_m = validate_positive_finite(max_distance_m, "max_distance_m")?;

    let graph = NetworkGraph::build(fc);
    if graph.edge_count == 0 {
        return Err("network layer contains no line geometry".into());
    }
    let Some(source) = graph.nearest_node(lng, lat) else {
        return Err("no network node near the given coordinate".into());
    };
    let (dist, _) = graph.dijkstra(source);

    let mut features = Vec::new();
    let mut reached_nodes = 0usize;
    let mut hull_pts: Vec<geo::Point<f64>> = Vec::new();
    // Full `(NodeKey, NodeKey)` preserves both longitude AND latitude!
    let mut seen_edges: HashSet<(NodeKey, NodeKey)> = HashSet::new();

    for (&u, &du) in &dist {
        if du > max_distance_m {
            continue;
        }
        reached_nodes += 1;
        let Some(&(ux, uy)) = graph.nodes.get(&u) else {
            continue;
        };
        hull_pts.push(geo::Point::from(Coord { x: ux, y: uy }));
        if let Some(neighbors) = graph.adj.get(&u) {
            for &(v, w, _) in neighbors {
                if du + w > max_distance_m {
                    continue;
                }
                let key = if u < v { (u, v) } else { (v, u) };
                if !seen_edges.insert(key) {
                    continue;
                }
                let Some(&(nvx, nvy)) = graph.nodes.get(&v) else {
                    continue;
                };
                features.push(Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(GeoValue::LineString(vec![
                        vec![ux, uy],
                        vec![nvx, nvy],
                    ]))),
                    id: None,
                    properties: Some(Map::from_iter([
                        ("type".into(), json!("Service Area Edge")),
                        (
                            "cost_from_facility_m".into(),
                            json!(((du + w) * 10.0).round() / 10.0),
                        ),
                    ])),
                    foreign_members: None,
                });
            }
        }
    }
    if features.is_empty() {
        return Err("nothing reachable within the given distance".into());
    }

    // Record exact edge count BEFORE appending the hull polygon (fixes off-by-1).
    let reachable_edges = features.len();

    if hull_pts.len() >= 3 {
        let hull = GeoMultiPoint::new(hull_pts).convex_hull();
        let ring: Vec<Vec<f64>> = hull.exterior().0.iter().map(|c| vec![c.x, c.y]).collect();
        if ring.len() >= 4 {
            features.push(Feature {
                bbox: None,
                geometry: Some(geojson::Geometry::new(GeoValue::Polygon(vec![ring]))),
                id: None,
                properties: Some(Map::from_iter([(
                    "type".into(),
                    json!("Service Area Hull"),
                )])),
                foreign_members: None,
            });
        }
    }

    Ok((
        FeatureCollection {
            bbox: None,
            features,
            foreign_members: None,
        },
        json!({
            "max_distance_m": max_distance_m,
            "reachable_nodes": reached_nodes,
            "reachable_edges": reachable_edges,
            "network_nodes": graph.nodes.len()
        }),
    ))
}

/// Origin-destination cost matrix over the road network.
pub fn od_cost_matrix(
    network_fc: &FeatureCollection,
    origins_fc: &FeatureCollection,
    destinations_fc: &FeatureCollection,
) -> Result<(FeatureCollection, JsonValue), String> {
    let graph = NetworkGraph::build(network_fc);
    if graph.edge_count == 0 {
        return Err("network layer contains no line geometry".into());
    }
    let origin_pts = crate::gis::spatial_statistics::feature_centroids(origins_fc);
    let dest_pts = crate::gis::spatial_statistics::feature_centroids(destinations_fc);
    if origin_pts.is_empty() || dest_pts.is_empty() {
        return Err("origin and destination layers must contain features".into());
    }
    let pairs = origin_pts.len().saturating_mul(dest_pts.len());
    if pairs > 10_000 {
        return Err("OD matrix limited to 10,000 origin-destination pairs".into());
    }

    let mut rows = Vec::new();
    let mut total: f64 = 0.0;
    let mut unreachable = 0usize;
    for (oi, &(olng, olat)) in origin_pts.iter().enumerate() {
        let Some(source) = graph.nearest_node(olng, olat) else {
            unreachable += dest_pts.len();
            continue;
        };
        let (dist, _) = graph.dijkstra(source);
        for (di, &(dlng, dlat)) in dest_pts.iter().enumerate() {
            let Some(target) = graph.nearest_node(dlng, dlat) else {
                unreachable += 1;
                continue;
            };
            match dist.get(&target) {
                Some(&d) => {
                    total += d;
                    let mut props = Map::new();
                    props.insert("origin_id".into(), json!(oi));
                    props.insert("destination_id".into(), json!(di));
                    props.insert(
                        "network_distance_m".into(),
                        json!((d * 10.0).round() / 10.0),
                    );
                    props.insert(
                        "network_distance_km".into(),
                        json!((d / 1000.0 * 100.0).round() / 100.0),
                    );
                    rows.push(Feature {
                        bbox: None,
                        geometry: Some(geojson::Geometry::new(GeoValue::LineString(vec![
                            vec![olng, olat],
                            vec![dlng, dlat],
                        ]))),
                        id: None,
                        properties: Some(props),
                        foreign_members: None,
                    });
                }
                None => unreachable += 1,
            }
        }
    }

    let solved = rows.len();
    let mean = if solved == 0 {
        0.0
    } else {
        total / solved as f64
    };
    Ok((
        FeatureCollection {
            bbox: None,
            features: rows,
            foreign_members: None,
        },
        json!({
            "origins": origin_pts.len(),
            "destinations": dest_pts.len(),
            "pairs": pairs,
            "solved": solved,
            "unreachable": unreachable,
            "mean_network_distance_km": (mean / 1000.0 * 100.0).round() / 100.0
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_fc(lines: Vec<Vec<(f64, f64)>>) -> FeatureCollection {
        FeatureCollection {
            bbox: None,
            features: lines
                .into_iter()
                .map(|pts| Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(GeoValue::LineString(
                        pts.into_iter().map(|(x, y)| vec![x, y]).collect(),
                    ))),
                    id: None,
                    properties: None,
                    foreign_members: None,
                })
                .collect(),
            foreign_members: None,
        }
    }

    fn point_fc(points: &[(f64, f64)]) -> FeatureCollection {
        FeatureCollection {
            bbox: None,
            features: points
                .iter()
                .map(|&(x, y)| Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![x, y]))),
                    id: None,
                    properties: None,
                    foreign_members: None,
                })
                .collect(),
            foreign_members: None,
        }
    }

    #[test]
    fn test_shortest_path_finds_l_route_and_accurate_time() {
        let fc = line_fc(vec![
            vec![(0.0, 0.0), (1.0, 0.0)],
            vec![(1.0, 0.0), (1.0, 1.0)],
        ]);
        let (out, summary) = shortest_path(&fc, 0.0, 0.0, 1.0, 1.0, "dijkstra").unwrap();
        assert!(!out.features.is_empty());
        let km = summary["total_distance_km"].as_f64().unwrap();
        assert!((km - 222.4).abs() < 2.0);
        // At 60 km/h, 222.4 km takes ~222.4 minutes (NOT 13,344 minutes!).
        let mins = summary["travel_time_min_at_60kmh"].as_f64().unwrap();
        assert!((mins - km).abs() < 0.2);

        let (_, s2) = shortest_path(&fc, 0.0, 0.0, 1.0, 1.0, "astar").unwrap();
        assert_eq!(summary["total_distance_km"], s2["total_distance_km"]);
    }

    #[test]
    fn test_service_area_preserves_north_south_streets() {
        // Two consecutive vertical segments along the exact same meridian x=0.0!
        let fc = line_fc(vec![
            vec![(0.0, 0.0), (0.0, 0.5)],
            vec![(0.0, 0.5), (0.0, 1.0)],
            vec![(0.0, 0.5), (0.5, 0.5)],
        ]);
        let (_out, summary) = service_area(&fc, 0.0, 0.0, 200_000.0).unwrap();
        assert_eq!(summary["reachable_nodes"], 4);
        assert_eq!(summary["reachable_edges"], 3);
    }

    #[test]
    fn test_shortest_path_no_route() {
        let fc = line_fc(vec![
            vec![(0.0, 0.0), (1.0, 0.0)],
            vec![(5.0, 5.0), (6.0, 6.0)],
        ]);
        assert!(shortest_path(&fc, 0.0, 0.0, 6.0, 6.0, "dijkstra").is_err());
    }

    #[test]
    fn test_od_cost_matrix() {
        let net = line_fc(vec![vec![(0.0, 0.0), (2.0, 0.0)]]);
        let origins = point_fc(&[(0.0, 0.0)]);
        let dests = point_fc(&[(1.0, 0.0), (2.0, 0.0)]);
        let (out, summary) = od_cost_matrix(&net, &origins, &dests).unwrap();
        assert_eq!(out.features.len(), 2);
        assert_eq!(summary["solved"], 2);
        assert!(summary["mean_network_distance_km"].as_f64().unwrap() > 0.0);
    }
}
