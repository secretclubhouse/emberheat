//! Matter endpoints for the heating zones
//!
//! One thermostat endpoint per zone (zone 0 is endpoint 1), all sized by
//! `NUM_ZONES`: [`NODE`] describes them to controllers and [`ZonesHandler`]
//! serves them.
//!
//! A single handler dispatches by endpoint and cluster instead of chaining one
//! handler per cluster per zone. A chain nests a future type per link, so seven
//! zones of five clusters would grow the Matter stack's futures (and the bump
//! allocator they live in) with every zone.

use log::debug;
use rs_matter_embassy::matter::dm::clusters::desc::{self, ClusterHandler as _};
use rs_matter_embassy::matter::dm::{
    Cluster, ClusterId, Dataver, Endpoint, Handler, MatchContext, Node, NonBlockingHandler,
    ReadContext, ReadReply, SemanticTag, WriteContext,
};
use rs_matter_embassy::matter::error::{Error, ErrorCode};
use rs_matter_embassy::matter::{clusters, devices};

use super::stack::{
    endpoint_to_zone, zone_to_endpoint, BindingHandler, DescriptorLoggingHandler, IdentifyHandler,
    MatterStackType, ThermostatUiConfigHandler, ZoneThermostatCluster, BINDING_CLUSTER,
    CLUSTER_BINDING, CLUSTER_IDENTIFY, CLUSTER_THERMOSTAT, CLUSTER_THERMOSTAT_UI_CONFIG,
    DEV_TYPE_THERMOSTAT, IDENTIFY_CLUSTER, THERMOSTAT_CLUSTER, THERMOSTAT_UI_CONFIG_CLUSTER,
};
use crate::config::NUM_ZONES;

/// Descriptor cluster ID (Matter spec 0x001D)
const CLUSTER_DESCRIPTOR: ClusterId = desc::DescHandler::CLUSTER.id;

/// "Common Number" standard semantic tag namespace; tag N means the number N
const NS_COMMON_NUMBER: u8 = 0x07;

/// Highest number the Common Number namespace defines
const MAX_COMMON_NUMBER: usize = 10;

const _: () = assert!(
    NUM_ZONES <= MAX_COMMON_NUMBER,
    "zones beyond 10 need semantic tags from another namespace"
);

/// Clusters served on every zone endpoint
const ZONE_CLUSTERS: &[Cluster<'static>] = clusters!(
    IDENTIFY_CLUSTER,
    BINDING_CLUSTER,
    THERMOSTAT_UI_CONFIG_CLUSTER,
    desc::CLUSTER_TAG_LIST,
    THERMOSTAT_CLUSTER
);

/// Number tag per zone (zone 0 is "One").
///
/// Matter requires endpoints with the same device type to carry distinct tags
/// so controllers can tell them apart.
const ZONE_TAGS: &[[SemanticTag<'static>; 1]; NUM_ZONES] = &{
    let mut tags = [[SemanticTag::new(NS_COMMON_NUMBER, 0)]; NUM_ZONES];
    let mut i = 0;
    while i < NUM_ZONES {
        tags[i] = [SemanticTag::new(NS_COMMON_NUMBER, i as u8 + 1)];
        i += 1;
    }
    tags
};

/// Root endpoint followed by one thermostat endpoint per zone
const ENDPOINTS: &[Endpoint<'static>; NUM_ZONES + 1] = &{
    const ROOT: Endpoint<'static> = MatterStackType::<0>::root_endpoint();
    let mut endpoints = [ROOT; NUM_ZONES + 1];
    let mut i = 0;
    while i < NUM_ZONES {
        endpoints[i + 1] = Endpoint::new(
            zone_to_endpoint(i),
            devices!(DEV_TYPE_THERMOSTAT),
            ZONE_CLUSTERS,
        )
        .with_tags(&ZONE_TAGS[i]);
        i += 1;
    }
    endpoints
};

/// The Matter node advertised to controllers
pub const NODE: Node<'static> = Node {
    endpoints: ENDPOINTS,
};

/// Cluster handlers of one zone endpoint
struct ZoneClusters {
    identify: IdentifyHandler,
    binding: BindingHandler,
    thermostat_ui: ThermostatUiConfigHandler,
    thermostat: ZoneThermostatCluster,
    descriptor: DescriptorLoggingHandler<desc::HandlerAdaptor<desc::DescHandler<'static>>>,
}

/// Serves every zone endpoint, dispatching by endpoint and cluster
pub struct ZonesHandler {
    zones: [ZoneClusters; NUM_ZONES],
}

impl ZonesHandler {
    /// Create the handlers for all zones; `dataver` supplies each cluster's
    /// random initial data version.
    pub fn new(mut dataver: impl FnMut() -> Dataver) -> Self {
        Self {
            zones: core::array::from_fn(|zone_index| {
                let endpoint = zone_to_endpoint(zone_index);
                ZoneClusters {
                    identify: IdentifyHandler::new(endpoint, dataver()),
                    binding: BindingHandler::new(dataver()),
                    thermostat_ui: ThermostatUiConfigHandler::new(dataver()),
                    thermostat: ZoneThermostatCluster::new(endpoint, dataver()),
                    descriptor: DescriptorLoggingHandler::new(
                        desc::DescHandler::new(dataver()).adapt(),
                        endpoint,
                    ),
                }
            }),
        }
    }

    fn zone(&self, endpoint_id: u16) -> Result<&ZoneClusters, Error> {
        endpoint_to_zone(endpoint_id)
            .and_then(|zone_index| self.zones.get(zone_index))
            .ok_or_else(|| ErrorCode::EndpointNotFound.into())
    }
}

impl Handler for ZonesHandler {
    fn read(&self, ctx: impl ReadContext, reply: impl ReadReply) -> Result<(), Error> {
        let zone = self.zone(ctx.attr().endpoint_id)?;
        match ctx.attr().cluster_id {
            CLUSTER_IDENTIFY => zone.identify.read(ctx, reply),
            CLUSTER_BINDING => zone.binding.read(ctx, reply),
            CLUSTER_THERMOSTAT_UI_CONFIG => zone.thermostat_ui.read(ctx, reply),
            CLUSTER_THERMOSTAT => zone.thermostat.read(ctx, reply),
            CLUSTER_DESCRIPTOR => zone.descriptor.read(ctx, reply),
            _ => Err(ErrorCode::ClusterNotFound.into()),
        }
    }

    fn write(&self, ctx: impl WriteContext) -> Result<(), Error> {
        let zone = self.zone(ctx.attr().endpoint_id)?;
        match ctx.attr().cluster_id {
            CLUSTER_IDENTIFY => zone.identify.write(ctx),
            CLUSTER_BINDING => zone.binding.write(ctx),
            CLUSTER_THERMOSTAT_UI_CONFIG => zone.thermostat_ui.write(ctx),
            CLUSTER_THERMOSTAT => zone.thermostat.write(ctx),
            CLUSTER_DESCRIPTOR => zone.descriptor.write(ctx),
            _ => Err(ErrorCode::ClusterNotFound.into()),
        }
    }

    // `invoke` keeps the default (CommandNotFound): no zone cluster has commands.

    fn bump_dataver(&self, ctx: impl MatchContext) {
        // A context without an endpoint or cluster addresses all of them
        let (endpoint, cluster) = (ctx.endpt(), ctx.cluster());
        debug!("Bump dataver: ep={:?} cluster={:?}", endpoint, cluster);
        for (zone_index, zone) in self.zones.iter().enumerate() {
            if endpoint.is_some_and(|e| e != zone_to_endpoint(zone_index)) {
                continue;
            }
            let hit = |id: ClusterId| cluster.is_none_or(|c| c == id);
            if hit(CLUSTER_IDENTIFY) {
                zone.identify.bump_dataver(&ctx);
            }
            if hit(CLUSTER_BINDING) {
                zone.binding.bump_dataver(&ctx);
            }
            if hit(CLUSTER_THERMOSTAT_UI_CONFIG) {
                zone.thermostat_ui.bump_dataver(&ctx);
            }
            if hit(CLUSTER_THERMOSTAT) {
                zone.thermostat.bump_dataver(&ctx);
            }
            if hit(CLUSTER_DESCRIPTOR) {
                zone.descriptor.bump_dataver(&ctx);
            }
        }
    }
}

// Every zone handler only touches atomics and constants
impl NonBlockingHandler for ZonesHandler {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_node_has_root_and_one_endpoint_per_zone() {
        assert_eq!(NODE.endpoints.len(), NUM_ZONES + 1);
        for (i, endpoint) in NODE.endpoints.iter().enumerate() {
            assert_eq!(endpoint.id, i as u16);
        }
    }

    #[test]
    fn test_zone_endpoints_have_distinct_tags() {
        for (i, endpoint) in NODE.endpoints[1..].iter().enumerate() {
            assert_eq!(endpoint.semantic_tags.len(), 1);
            assert_eq!(endpoint.semantic_tags[0].tag, i as u8 + 1);
        }
    }
}
