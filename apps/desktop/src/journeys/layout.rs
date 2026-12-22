use std::collections::{HashMap, HashSet};

use mh_protocol::journeys::{Journey, Platform, Screen};

use super::shot;
use crate::app::AppState;
use crate::panel;

const DESKTOP_W: f32 = 280.0;
const MOBILE_W: f32 = 176.0;
const DESKTOP_RATIO: f32 = 900.0 / 1440.0;
const MOBILE_RATIO: f32 = 844.0 / 390.0;

const PAD_X: f32 = 56.0;
const PAD_TOP: f32 = 64.0;
const PAD_BOTTOM: f32 = 72.0;
const H_GAP: f32 = 72.0;
const H_GAP_LABELED: f32 = 104.0;
const META_H: f32 = 42.0;
const BRANCH_PILL_H: f32 = 34.0;
const BRANCH_GAP_Y: f32 = 96.0;
const REGION_PAD_X: f32 = 28.0;
const REGION_PAD_TOP: f32 = 52.0;
const REGION_PAD_BOTTOM: f32 = 28.0;

#[derive(Clone, Debug)]
pub struct NodeLayout {
    pub id: String,
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub frame_h: f32,
}

impl NodeLayout {
    pub fn rect(&self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

#[derive(Clone, Debug)]
pub struct EdgeLayout {
    pub points: Vec<[f32; 2]>,
    pub label: Option<String>,
    pub label_at: Option<[f32; 2]>,
}

#[derive(Clone, Debug)]
pub struct RegionLayout {
    pub branch_id: String,
    pub title: String,
    pub screens: usize,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct BoardLayout {
    pub width: f32,
    pub height: f32,
    pub nodes: Vec<NodeLayout>,
    pub edges: Vec<EdgeLayout>,
    pub regions: Vec<RegionLayout>,
    pub start_rect: Option<[f32; 4]>,
}

pub fn screen_ratio(s: &AppState, platform: Platform, screen: &Screen, dark: bool) -> f32 {
    let preferred = if dark {
        screen.dark_size.or(screen.light_size)
    } else {
        screen.light_size.or(screen.dark_size)
    };
    if let Some([w, h]) = preferred
        && w > 0
        && h > 0
    {
        let ratio = h as f32 / w as f32;
        s.journeys
            .known_ratios
            .borrow_mut()
            .insert(screen.id.clone(), ratio);
        return ratio;
    }
    if let Some(ratio) = s.journeys.known_ratios.borrow().get(&screen.id).copied() {
        return ratio;
    }
    for path in [shot(screen, dark), shot(screen, !dark)]
        .into_iter()
        .flatten()
    {
        if let Some([w, h]) = panel::known_size(s, path)
            && w > 0
            && h > 0
        {
            let ratio = h as f32 / w as f32;
            s.journeys
                .known_ratios
                .borrow_mut()
                .insert(screen.id.clone(), ratio);
            return ratio;
        }
    }
    match platform {
        Platform::Mobile => MOBILE_RATIO,
        Platform::DesktopWeb => DESKTOP_RATIO,
    }
}

pub fn screen_hint_size(screen: &Screen, dark: bool) -> Option<[u32; 2]> {
    if dark {
        screen.dark_size.or(screen.light_size)
    } else {
        screen.light_size.or(screen.dark_size)
    }
}

pub fn build(s: &AppState, journey: &Journey, dark: bool) -> BoardLayout {
    let base_w = match journey.platform {
        Platform::Mobile => MOBILE_W,
        Platform::DesktopWeb => DESKTOP_W,
    };

    let branch_screen_ids: HashSet<&str> = journey
        .branches
        .iter()
        .flat_map(|b| b.screens.iter().map(String::as_str))
        .collect();

    let by_id: HashMap<&str, (usize, &Screen)> = journey
        .screens
        .iter()
        .enumerate()
        .map(|(idx, screen)| (screen.id.as_str(), (idx, screen)))
        .collect();

    let main_screens: Vec<(usize, &Screen)> = journey
        .screens
        .iter()
        .enumerate()
        .filter(|(_, screen)| !branch_screen_ids.contains(screen.id.as_str()))
        .collect();

    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut regions = Vec::new();
    let mut node_index_by_id: HashMap<String, usize> = HashMap::new();

    let mut cursor_x = PAD_X;
    let mut main_bottom = PAD_TOP;
    for (pos, (index, screen)) in main_screens.iter().enumerate() {
        let ratio = screen_ratio(s, journey.platform, screen, dark);
        let frame_h = (base_w * ratio).round();
        let branches_here = journey
            .branches
            .iter()
            .filter(|b| b.from == screen.id)
            .count();
        let total_h = frame_h + META_H + branches_here as f32 * BRANCH_PILL_H;
        let node = NodeLayout {
            id: screen.id.clone(),
            index: *index,
            x: cursor_x,
            y: PAD_TOP,
            w: base_w,
            h: total_h,
            frame_h,
        };
        main_bottom = main_bottom.max(node.y + node.h);
        node_index_by_id.insert(screen.id.clone(), nodes.len());
        nodes.push(node);

        if pos + 1 < main_screens.len() {
            let gap = if screen.next_label.is_some() {
                H_GAP_LABELED
            } else {
                H_GAP
            };
            let next_screen = main_screens[pos + 1].1;
            let next_ratio = screen_ratio(s, journey.platform, next_screen, dark);
            let next_frame_h = (base_w * next_ratio).round();
            let y1 = PAD_TOP + frame_h * 0.5;
            let y2 = PAD_TOP + next_frame_h * 0.5;
            let x1 = cursor_x + base_w;
            let x2 = cursor_x + base_w + gap;
            let mid_x = (x1 + x2) * 0.5;
            let points = if (y1 - y2).abs() < 1.0 {
                vec![[x1, y1], [x2, y1]]
            } else {
                vec![[x1, y1], [mid_x, y1], [mid_x, y2], [x2, y2]]
            };
            let label = screen.next_label.clone().filter(|l| !l.trim().is_empty());
            let label_at = label.as_ref().map(|_| [mid_x, (y1 + y2) * 0.5 - 14.0]);
            edges.push(EdgeLayout {
                points,
                label,
                label_at,
            });
            cursor_x += base_w + gap;
        } else {
            cursor_x += base_w;
        }
    }

    let mut branch_cursor_y = main_bottom + BRANCH_GAP_Y;
    for branch in &journey.branches {
        if !s.journeys.expanded_branches.contains(&branch.id) {
            continue;
        }
        let Some(&from_idx) = node_index_by_id.get(&branch.from) else {
            continue;
        };
        let from_node = nodes[from_idx].clone();
        let screens_in_branch: Vec<(usize, &Screen)> = branch
            .screens
            .iter()
            .filter_map(|id| by_id.get(id.as_str()).copied())
            .collect();
        if screens_in_branch.is_empty() {
            continue;
        }

        let start_x = from_node.x.max(PAD_X + REGION_PAD_X);
        let mut bx = start_x;
        let by = branch_cursor_y + REGION_PAD_TOP;
        let mut max_frame_bottom = by;
        let first_ratio = screen_ratio(s, journey.platform, screens_in_branch[0].1, dark);
        let first_frame_h = (base_w * first_ratio).round();

        let from_cx = from_node.x + from_node.w * 0.5;
        let from_bottom = from_node.y + from_node.h + 4.0;
        let target_cx = start_x + base_w * 0.5;
        let elbow_y = branch_cursor_y - 24.0;
        let branch_edge_points = if (from_cx - target_cx).abs() < 2.0 {
            vec![[from_cx, from_bottom], [target_cx, by]]
        } else {
            vec![
                [from_cx, from_bottom],
                [from_cx, elbow_y],
                [target_cx, elbow_y],
                [target_cx, by],
            ]
        };
        let branch_label = (!branch.action.trim().is_empty()).then(|| branch.action.clone());
        edges.push(EdgeLayout {
            points: branch_edge_points,
            label: branch_label,
            label_at: Some([(from_cx + target_cx) * 0.5, elbow_y - 14.0]),
        });

        for (pos, (index, screen)) in screens_in_branch.iter().enumerate() {
            let ratio = screen_ratio(s, journey.platform, screen, dark);
            let frame_h = (base_w * ratio).round();
            let total_h = frame_h + META_H;
            let node = NodeLayout {
                id: screen.id.clone(),
                index: *index,
                x: bx,
                y: by,
                w: base_w,
                h: total_h,
                frame_h,
            };
            max_frame_bottom = max_frame_bottom.max(by + total_h);
            node_index_by_id.insert(screen.id.clone(), nodes.len());
            nodes.push(node);

            if pos + 1 < screens_in_branch.len() {
                let gap = if screen.next_label.is_some() {
                    H_GAP_LABELED
                } else {
                    H_GAP
                };
                let next_screen = screens_in_branch[pos + 1].1;
                let next_ratio = screen_ratio(s, journey.platform, next_screen, dark);
                let next_frame_h = (base_w * next_ratio).round();
                let y1 = by + frame_h * 0.5;
                let y2 = by + next_frame_h * 0.5;
                let x1 = bx + base_w;
                let x2 = bx + base_w + gap;
                let mid_x = (x1 + x2) * 0.5;
                let points = if (y1 - y2).abs() < 1.0 {
                    vec![[x1, y1], [x2, y1]]
                } else {
                    vec![[x1, y1], [mid_x, y1], [mid_x, y2], [x2, y2]]
                };
                let label = screen.next_label.clone().filter(|l| !l.trim().is_empty());
                let label_at = label.as_ref().map(|_| [mid_x, (y1 + y2) * 0.5 - 14.0]);
                edges.push(EdgeLayout {
                    points,
                    label,
                    label_at,
                });
                bx += base_w + gap;
            } else {
                bx += base_w;
            }
        }
        let _ = first_frame_h;
        let region_rect = [
            start_x - REGION_PAD_X,
            branch_cursor_y,
            (bx - start_x) + REGION_PAD_X * 2.0,
            (max_frame_bottom - branch_cursor_y) + REGION_PAD_BOTTOM,
        ];
        regions.push(RegionLayout {
            branch_id: branch.id.clone(),
            title: branch.title.clone(),
            screens: screens_in_branch.len(),
            rect: region_rect,
        });
        branch_cursor_y = region_rect[1] + region_rect[3] + 44.0;
    }

    let mut max_x = cursor_x + PAD_X;
    let mut max_y = main_bottom + PAD_BOTTOM;
    for node in &nodes {
        max_x = max_x.max(node.x + node.w + PAD_X);
        max_y = max_y.max(node.y + node.h + PAD_BOTTOM);
    }
    for region in &regions {
        max_x = max_x.max(region.rect[0] + region.rect[2] + PAD_X);
        max_y = max_y.max(region.rect[1] + region.rect[3] + PAD_BOTTOM);
    }

    let start_rect = nodes.first().map(NodeLayout::rect);
    BoardLayout {
        width: max_x.max(320.0),
        height: max_y.max(240.0),
        nodes,
        edges,
        regions,
        start_rect,
    }
}

pub fn frames_in(nodes: &[NodeLayout], area: [f32; 4]) -> Vec<String> {
    let [ax, ay, aw, ah] = area;
    nodes
        .iter()
        .filter(|n| ax < n.x + n.w && n.x < ax + aw && ay < n.y + n.frame_h && n.y < ay + ah)
        .map(|n| n.id.clone())
        .collect()
}
