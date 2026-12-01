//! Endless Evolution V4.0 public contract design.
//!
//! Standard-library-only declarations. This is not a game engine implementation.
//! No function here claims to simulate, validate, commit, persist, or call an LLM.
//! Implementations must enforce the invariants documented below; public structs
//! are data carriers, not evidence that untrusted input has passed validation.
//!
//! The workspace compiles these public types with Rust 2024. The I0 game
//! implements a bounded runtime; the full WorldRuntime trait remains a target.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::num::NonZeroU128;
use std::sync::Arc;

macro_rules! id128 {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u128);
    )+};
}

id128!(
    WorldId,
    BranchId,
    RegionId,
    CohortId,
    StratumId,
    EntityId,
    OrganizationId,
    FacilityId,
    TransitId,
    KnowledgeId,
    AccountId,
    ResourceId,
    UnitId,
    ConservedComponentId,
    FieldId,
    SignalId,
    RequestId,
    TransactionId,
    EventId,
    ProposalId,
    PreviewId,
    ExperimentId,
    ActorId,
    GrantId,
    CollectionId,
    SnapshotId,
    StepId,
    StreamId,
    PolicyId,
);

/// Content hashes use a manifest-pinned hashing/canonicalization specification.
/// Bytes must be verified against content, not trusted because a sender supplied them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentHash(pub [u8; 32]);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GenomeId(pub ContentHash);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleSetId(pub ContentHash);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CollectionEpoch(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventSequence(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SimInstant(pub u128);

/// Both instants use the branch's pinned time basis. Require start <= end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimWindow {
    pub start: SimInstant,
    pub end: SimInstant,
}

/// Canonical rational. The trusted importer reduces numerator/denominator;
/// a zero numerator is normalized to denominator=1. No floating serialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rational {
    pub numerator: i128,
    pub denominator: NonZeroU128,
}

/// Dimension exponents; energy is derived from mass, length, and time.
/// Game-specific conservation components are declared separately below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimension {
    pub mass: i8,
    pub length: i8,
    pub time: i8,
    pub temperature: i8,
    pub amount_of_substance: i8,
    pub electric_current: i8,
    pub luminous_intensity: i8,
    pub information: i8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitDefinition {
    pub id: UnitId,
    pub symbol: String,
    pub dimension: Dimension,
    pub quantum_in_base_units: Rational,
}

/// Nonnegative stock in resource-specific quanta. Accepted values must also be
/// <= i128::MAX, so checked signed delta arithmetic has an explicit domain.
/// Wire encoding is a canonical decimal STRING, not an arbitrary JSON number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    pub quanta: u128,
    pub unit: UnitId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuantityDelta {
    pub quanta: i128,
    pub unit: UnitId,
}

/// A derived numerical value. A validator must reject NaN and infinities.
/// Floating values are never an untyped substitute for authoritative stock.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasuredScalar {
    pub value: f64,
    pub unit: UnitId,
    pub model: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceDefinition {
    pub id: ResourceId,
    pub name: String,
    pub stock_unit: UnitId,
    pub conserved_components: BTreeMap<ConservedComponentId, Rational>,
    pub permitted_carriers: Vec<ContentHash>,
    pub transport_contract: ContentHash,
    pub science_tier: ScienceTier,
}

/// Assessment of correspondence to real-world science, separate from software tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScienceTier {
    Grounded,
    Plausible,
    Speculative,
    Fictional,
}

/// Evidence status is meaningful only together with scope, build, and test records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceStatus {
    DesignSpec,
    FixtureChecked,
    ReferenceReproduced,
    EngineTested,
    IntegratedTested,
    Measured,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceRef {
    pub status: EvidenceStatus,
    pub scope: String,
    pub report: ContentHash,
    pub executor_build: Option<ContentHash>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectKey {
    Region(RegionId),
    Cohort(CohortId),
    Entity(EntityId),
    Organization(OrganizationId),
    Facility(FacilityId),
    Transit(TransitId),
    Knowledge(KnowledgeId),
    Account(AccountId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CollectionKey {
    pub collection: CollectionId,
    /// A canonical query/index partition; not a raw SQL or executable string.
    pub partition: ContentHash,
}

/// Collection epochs protect range queries and absence assertions from phantoms.
/// A revision list without the corresponding query epoch is insufficient when
/// correctness depends on the complete set of competitors/occupants/members.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadSet {
    pub objects: BTreeMap<ObjectKey, Revision>,
    pub collections: BTreeMap<CollectionKey, CollectionEpoch>,
    pub immutable_content: Vec<ContentHash>,
}

#[derive(Debug, Clone)]
pub struct ReadResult<T> {
    pub value: T,
    pub dependencies: ReadSet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub snapshot: SnapshotId,
    pub world: WorldId,
    pub branch: BranchId,
    pub revision: Revision,
    /// Global causally safe frontier; region-local frontiers are separate.
    pub committed_frontier: SimInstant,
    pub last_event: EventSequence,
    pub ruleset: RuleSetId,
    pub time_basis: ContentHash,
    pub engine_build: ContentHash,
    pub state_root: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountOwner {
    Object(ObjectKey),
    Boundary(ContentHash),
    DissipationSink(ContentHash),
    QuantizationRemainder(ContentHash),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountState {
    pub id: AccountId,
    pub revision: Revision,
    pub owner: AccountOwner,
    pub stocks: BTreeMap<ResourceId, Quantity>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegionState {
    pub id: RegionId,
    pub revision: Revision,
    pub parent_domain: Option<RegionId>,
    /// Local integration frontier, which may be ahead of the global safe frontier.
    pub frontier: SimInstant,
    pub environment: BTreeMap<FieldId, MeasuredScalar>,
    pub accounts: Vec<AccountId>,
    pub neighbors: Vec<RegionId>,
    pub geometry: ContentHash,
    pub exchange_contract: ContentHash,
}

/// Joint condition is a content-addressed distribution cell, not independent
/// marginal averages. Its schema must include every variable required by the
/// registered transition kernel (age, health, infection, stage, stores, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CohortStratum {
    pub id: StratumId,
    pub genome: GenomeId,
    pub phase: ContentHash,
    pub joint_condition: ContentHash,
    pub count: u128,
    pub accounts: Vec<AccountId>,
    pub ancestry_index: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CohortState {
    pub id: CohortId,
    pub revision: Revision,
    pub region: RegionId,
    pub strata: Vec<CohortStratum>,
    pub aggregation_license: ContentHash,
}

/// Rendering samples are not EntityState. Materialization creates a real entity
/// and atomically subtracts its count/resources/state from the source stratum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityState {
    pub id: EntityId,
    pub revision: Revision,
    pub region: RegionId,
    pub genome: GenomeId,
    pub body_graph: ContentHash,
    pub physiology: ContentHash,
    pub behavior_state: ContentHash,
    pub memory: Option<ContentHash>,
    pub accounts: Vec<AccountId>,
    pub origin: EntityOrigin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityOrigin {
    NaturalBirth(EventId),
    ScenarioInitialization(EventId),
    EngineeredBirth(EventId),
    /// This does not manufacture a detailed pre-materialization personal history.
    CohortMaterialization {
        event: EventId,
        cohort: CohortId,
        stratum: StratumId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganizationState {
    pub id: OrganizationId,
    pub revision: Revision,
    pub members_index: ContentHash,
    pub institution_rules: ContentHash,
    pub knowledge_index: ContentHash,
    pub accounts: Vec<AccountId>,
    /// A society need not be a Darwinian reproductive individual.
    pub unit_lifecycle: Option<ContentHash>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeState {
    pub id: KnowledgeId,
    pub revision: Revision,
    pub holder: ObjectKey,
    pub proposition: ContentHash,
    pub epistemic_state: ContentHash,
    pub supporting_events: Vec<EventId>,
    pub accessible_since: SimInstant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FacilityState {
    pub id: FacilityId,
    pub revision: Revision,
    pub owner: ObjectKey,
    pub region: RegionId,
    pub equipment: ContentHash,
    pub active_jobs: ContentHash,
    pub accounts: Vec<AccountId>,
}

/// Cargo remains owned by this transit until one atomic arrival/loss/cancellation
/// event assigns it elsewhere. No destination breeding or consumption beforehand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitState {
    pub id: TransitId,
    pub revision: Revision,
    pub source: RegionId,
    pub destination: RegionId,
    pub departure: SimInstant,
    pub earliest_arrival: SimInstant,
    pub cargo_accounts: Vec<AccountId>,
    pub carried_objects: Vec<ObjectKey>,
    pub payload_content: Vec<ContentHash>,
    pub route_model: ContentHash,
    pub progress_state: ContentHash,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectRecord {
    Region(RegionState),
    Cohort(CohortState),
    Entity(EntityState),
    Organization(OrganizationState),
    Facility(FacilityState),
    Transit(TransitState),
    Knowledge(KnowledgeState),
    Account(AccountState),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentObject {
    pub hash: ContentHash,
    pub schema: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionQuery {
    pub parent: Option<RegionId>,
    pub neighbor_of: Option<RegionId>,
}

/// Actual immutable state access. NotFound returns None with dependencies that
/// protect absence where necessary; it must not silently fabricate zero state.
/// ReadResult dependencies are merged into subsequent transaction read sets.
pub trait ReadSnapshot: Send + Sync {
    fn header(&self) -> &SnapshotHeader;
    fn region(&self, id: RegionId) -> Result<ReadResult<Option<Arc<RegionState>>>, ContractError>;
    fn account(
        &self,
        id: AccountId,
    ) -> Result<ReadResult<Option<Arc<AccountState>>>, ContractError>;
    fn cohort(&self, id: CohortId) -> Result<ReadResult<Option<Arc<CohortState>>>, ContractError>;
    fn entity(&self, id: EntityId) -> Result<ReadResult<Option<Arc<EntityState>>>, ContractError>;
    fn object(
        &self,
        key: ObjectKey,
    ) -> Result<ReadResult<Option<Arc<ObjectRecord>>>, ContractError>;
    fn regions(&self, query: &RegionQuery) -> Result<ReadResult<Vec<RegionId>>, ContractError>;
    fn content(&self, hash: ContentHash) -> Result<Arc<ContentObject>, ContractError>;
    fn resource(&self, id: ResourceId) -> Result<Arc<ResourceDefinition>, ContractError>;
    fn unit(&self, id: UnitId) -> Result<Arc<UnitDefinition>, ContractError>;
    fn events(
        &self,
        after: EventSequence,
        limit: usize,
    ) -> Result<Vec<Arc<CommittedEvent>>, ContractError>;
}

/// Logical stochastic namespace. Allocation/order is specified by the pinned
/// kernel, never by thread ID, logging calls, wall-clock completion, or UI frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RngAddress {
    pub world_seed: [u8; 32],
    pub branch_stream: StreamId,
    pub mapping_version: ContentHash,
    pub step: StepId,
    pub kernel: ContentHash,
    pub subject: ContentHash,
    pub channel: String,
    pub invocation_index: u128,
}

/// Philox-4x32-10 physical block address. Mapping from the logical namespace must
/// specify domain separation, encoding, collision treatment, and counter overflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhiloxBlock {
    pub key: [u32; 2],
    pub counter: [u32; 4],
    pub first_lane: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RngTrace {
    pub address: RngAddress,
    pub block: PhiloxBlock,
    pub blocks_consumed: u128,
    pub distribution_algorithm: ContentHash,
    pub parameter_hash: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionSource {
    Natural {
        kernel: ContentHash,
    },
    PlayerCommand {
        actor: ActorId,
        request: RequestId,
    },
    AgentPlan {
        actor: ActorId,
        proposal: ProposalId,
        policy: PolicyId,
    },
    ScenarioInitialization {
        scenario: ContentHash,
    },
    RepresentationChange {
        license: ContentHash,
    },
    RuleMigration {
        from: RuleSetId,
        to: RuleSetId,
        migration: ContentHash,
    },
}

/// Identifies a verified grant; supplying an ID is not itself authorization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorizationRef {
    pub actor: ActorId,
    pub grant: GrantId,
    pub scope_hash: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerDelta {
    pub account: AccountId,
    pub resource: ResourceId,
    pub amount: QuantityDelta,
    pub process: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopulationDelta {
    pub cohort: CohortId,
    pub stratum: StratumId,
    pub delta: i128,
    pub reason: PopulationChangeReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopulationChangeReason {
    Birth,
    Death,
    Migration,
    Materialization,
    Aggregation,
    PhaseTransition,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObjectDelta {
    Create(ObjectRecord),
    Replace {
        expected: Revision,
        record: ObjectRecord,
    },
    Remove {
        object: ObjectKey,
        expected: Revision,
        termination: ContentHash,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContributorRole {
    PrimaryParent,
    AdditionalParent,
    Donor,
    Host,
    Symbiont,
    EngineeringTemplate,
    Manufacturer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InheritanceContributor {
    pub role: ContributorRole,
    pub source_object: Option<ObjectKey>,
    pub source_genome: Option<GenomeId>,
    pub contribution_map: ContentHash,
}

/// Multiple contributors, separate from GenomeId content identity.
/// A contribution map may encode recombination ranges or transferred modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineageEdge {
    pub child: ObjectKey,
    pub child_genome: Option<GenomeId>,
    pub contributors: Vec<InheritanceContributor>,
    pub edit_path: ContentHash,
    pub channel: InheritanceChannel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InheritanceChannel {
    Genetic,
    Cultural,
    Technological,
    Ecological,
}

/// Extra assertions are additive; mandatory global invariants cannot be removed
/// by omitting this list or replacing it with assertions supplied by an LLM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticAssertion {
    ComponentBalance {
        component: ConservedComponentId,
        accounts: Vec<AccountId>,
    },
    UniqueOwnership {
        object: ObjectKey,
    },
    PopulationPartition {
        cohort: CohortId,
        entities: Vec<EntityId>,
    },
    ArrivalNotBefore {
        transit: TransitId,
        earliest: SimInstant,
    },
    RegisteredContract {
        contract: ContentHash,
        inputs: ContentHash,
    },
}

/// A proposed atomic update, never a self-certified valid update.
/// The runtime validates authorization, idempotency, read sets, units, references,
/// resource capacity, lineage, time, and all mandatory invariants before commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Transaction {
    pub id: TransactionId,
    pub request: RequestId,
    pub input_hash: ContentHash,
    pub world: WorldId,
    pub branch: BranchId,
    pub base_snapshot: SnapshotId,
    pub base_revision: Revision,
    pub window: SimWindow,
    pub ruleset: RuleSetId,
    pub source: TransitionSource,
    pub authorization: AuthorizationRef,
    pub reads: ReadSet,
    pub ledger: Vec<LedgerDelta>,
    pub population: Vec<PopulationDelta>,
    pub objects: Vec<ObjectDelta>,
    pub lineage: Vec<LineageEdge>,
    pub new_content: Vec<ContentObject>,
    pub assertions: Vec<SemanticAssertion>,
    pub rng: Vec<RngTrace>,
    pub parent_events: Vec<EventId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitReceipt {
    pub transaction: TransactionId,
    pub request: RequestId,
    pub input_hash: ContentHash,
    pub event: EventId,
    pub sequence: EventSequence,
    pub resulting_revision: Revision,
    pub state_root: ContentHash,
}

/// A committed record is appended only after the durable transaction succeeds.
/// Rejected attempts belong to a separate diagnostic stream.
#[derive(Debug, Clone, PartialEq)]
pub struct CommittedEvent {
    pub receipt: CommitReceipt,
    pub transaction: Arc<Transaction>,
    pub accepted_external_inputs: Vec<ContentHash>,
    pub executor_build: ContentHash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskRole {
    Innovation,
    EcologyHypothesis,
    GodIntent,
    CivilizationAction,
    Research,
    Culture,
    Dialogue,
    Historian,
    Explain,
    PrimitiveExtension,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InnovationMode {
    NaturalCache,
    AssistedExperiment,
    RuleResearch,
}

/// Created by a trusted caller and attached by the trusted gateway. The model
/// does not generate this binding, request identity, or permitted operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestBinding {
    pub request: RequestId,
    pub world: WorldId,
    pub branch: BranchId,
    pub base_revision: Revision,
    pub context_hash: ContentHash,
    pub base_object_hash: ContentHash,
    pub ruleset: RuleSetId,
    pub task: TaskRole,
    pub schema: ContentHash,
    pub prompt: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedTaskRequest {
    pub binding: RequestBinding,
    pub actor: ActorId,
    pub allowed_refs: Vec<ContentHash>,
    pub allowed_operations: Vec<ContentHash>,
    pub authorization: AuthorizationRef,
    pub context: ContentHash,
    pub compute_budget: ContentHash,
    pub expires_at: Option<SimInstant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneticEdit {
    pub operator: ContentHash,
    pub target: ContentHash,
    pub before: ContentHash,
    pub after: ContentHash,
    pub prerequisite_state: ContentHash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnovationCandidate {
    pub mode: InnovationMode,
    pub parent_genomes: Vec<GenomeId>,
    pub edits: Vec<GeneticEdit>,
    pub candidate_ir: ContentHash,
    pub mechanism_text: String,
    pub predicted_costs: ContentHash,
    pub falsification_tests: Vec<ContentHash>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDraft {
    pub operation: ContentHash,
    pub arguments: ContentHash,
    pub target_objects: Vec<ObjectKey>,
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposalPayload {
    Innovation(InnovationCandidate),
    Experiment {
        plan: ContentHash,
        hypothesis: String,
    },
    Command(CommandDraft),
    AgentPlan {
        plan: ContentHash,
        knowledge_refs: Vec<KnowledgeId>,
    },
    Narrative {
        text: String,
        event_refs: Vec<EventId>,
    },
    PrimitiveExtension {
        brief: ContentHash,
    },
}

/// The kind must match the typed body variant and the trusted task role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalKind {
    Innovation,
    Experiment,
    Command,
    AgentPlan,
    Narrative,
    PrimitiveExtension,
}

/// The ONLY candidate fields generated by the model. source_refs are claimed
/// evidence references to check against the allowed context, not trusted origin
/// metadata or permission grants. science_tier is also a candidate assertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCandidate {
    pub kind: ProposalKind,
    pub science_tier: ScienceTier,
    pub source_refs: Vec<ContentHash>,
    pub body: ProposalPayload,
}

/// A completed request may return no candidate. Refusal, truncation, and timeout
/// are request states supplied by the provider adapter, not CandidateState values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelReply {
    Candidates(Vec<ModelCandidate>),
    NoProposal {
        reason_code: String,
        explanation: String,
    },
}

/// Execution origin is independent of science tier and evidence status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionMode {
    OfflineFixture,
    RecordedResponse,
    LiveModel,
}

/// Written by the trusted gateway from actual execution metadata, NEVER by the
/// model. For LiveModel, provider_id and model_id must identify the actual call.
/// A recording retains the recorded model identity rather than claiming a new call.
/// response_hash is SHA-256 of the original reply bytes, before parsing/enveloping;
/// it does not hash this struct or an envelope containing itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayProvenance {
    pub execution_mode: ExecutionMode,
    pub source_ref: ContentHash,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub provider_request_id: Option<String>,
    pub prompt_hash: ContentHash,
    pub schema_version: String,
    pub response_hash: ContentHash,
    pub gateway_build: ContentHash,
    pub attempt: u32,
}

/// Trusted gateway envelope around a parsed model candidate. The gateway assigns
/// id/binding/provenance; the model supplies only ModelCandidate. All claims still
/// undergo local schema, semantic, authority, and experimental validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub id: ProposalId,
    pub binding: RequestBinding,
    pub candidate: ModelCandidate,
    pub provenance: GatewayProvenance,
}

/// Transport/execution lifecycle of one request attempt. Completed may yield zero
/// or multiple candidates; it does not mean that any candidate passed validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestState {
    Queued,
    Dispatched,
    Completed,
    Refused,
    Incomplete,
    TimedOut,
    Cancelled,
}

/// Trusted candidate-processing lifecycle, separate from request transport.
/// Registered never means admitted; admission requires a lawful world event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateState {
    Proposed,
    Parsed,
    SemanticallyValidated,
    Sandboxed,
    Evaluated,
    Registered,
    Admitted,
    Rejected,
    Expired,
}

/// A request ID is retained across retries while attempt increases. candidate_ids
/// may be empty after Completed. Provenance is absent before a response exists.
/// execution_mode must match any attached gateway provenance. NoProposal is a
/// Completed request with zero candidates and an optional completion_note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRecord {
    pub request: RequestId,
    pub attempt: u32,
    pub state: RequestState,
    pub execution_mode: ExecutionMode,
    pub candidate_ids: Vec<ProposalId>,
    pub provenance: Option<GatewayProvenance>,
    pub completion_note: Option<String>,
    pub failure: Option<ContractError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalRecord {
    pub proposal: ProposalId,
    pub state: CandidateState,
    pub validation_reports: Vec<ContentHash>,
    pub experiment_reports: Vec<ContentHash>,
    pub admission_event: Option<EventId>,
    pub failure: Option<ContractError>,
}

/// Format checks, semantic checks, and simulation experiments are different facts.
/// A report supplied by a model is not an executor-owned validation receipt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    pub input_hash: ContentHash,
    pub ruleset: RuleSetId,
    pub validator_build: ContentHash,
    pub checks: Vec<CheckResult>,
    pub evidence_status: EvidenceStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    pub check_id: String,
    pub passed: bool,
    pub failure: Option<ContractError>,
    pub observations: Option<ContentHash>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewReceipt {
    pub id: PreviewId,
    pub request: RequestId,
    pub input_hash: ContentHash,
    pub base_snapshot: SnapshotId,
    pub reads: ReadSet,
    pub estimated_effects: ContentHash,
    pub exact_costs: Vec<LedgerDelta>,
    pub uncertainties: Vec<String>,
    pub expiry: Option<SimInstant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRequest {
    pub id: RequestId,
    pub world: WorldId,
    pub branch: BranchId,
    pub authorization: AuthorizationRef,
    pub draft: CommandDraft,
    pub confirmed_preview: Option<PreviewId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayKind {
    /// Apply retained committed facts without network/model calls.
    EventApplication,
    /// Rerun a pinned engine/rules/input/RNG combination; stricter dependencies.
    PinnedResimulation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayRequest {
    pub world: WorldId,
    pub branch: BranchId,
    pub from: SnapshotId,
    pub through: EventSequence,
    pub kind: ReplayKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchRngPolicy {
    Independent,
    ExplicitCommonRandomNumbers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRequest {
    pub request: RequestId,
    pub source: SnapshotId,
    pub authorization: AuthorizationRef,
    pub rng_policy: BranchRngPolicy,
    pub coupling_spec: Option<ContentHash>,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvanceRequest {
    pub world: WorldId,
    pub branch: BranchId,
    pub target: SimInstant,
    pub wall_budget_millis: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvanceReceipt {
    /// Global causally safe frontier; compare this with the requested target.
    /// Region-local progress may be ahead and is exposed by RegionState.
    pub committed_frontier: SimInstant,
    pub last_event: EventSequence,
    pub stop_reason: AdvanceStopReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdvanceStopReason {
    TargetReached,
    WallBudgetReached,
    Cancelled,
    CausalBarrier,
    NeedsRefinement,
    Failed(ContractError),
}

/// WorldRuntime is the sole public authoritative write boundary.
///
/// commit() MUST revalidate the draft, even if a prior validation report exists.
/// Same request/transaction plus same input returns the existing receipt; same ID
/// with different input is IdempotencyConflict. Failure applies no partial state.
/// Persistence succeeds before a new snapshot is published. There is deliberately
/// no public "mark_validated" constructor or method accepting a model's passed flag.
///
/// submit_proposal() validates/queues a proposal; it cannot directly create a
/// mutation, organism, technology, resource grant, or narrative fact in the world.
pub trait WorldRuntime {
    fn snapshot(
        &self,
        world: WorldId,
        branch: BranchId,
    ) -> Result<Arc<dyn ReadSnapshot>, ContractError>;
    fn preview(&self, request: &CommandRequest) -> Result<PreviewReceipt, ContractError>;
    fn execute_command(&mut self, request: CommandRequest) -> Result<CommitReceipt, ContractError>;
    fn validate(&self, transaction: &Transaction) -> Result<ValidationReport, ContractError>;
    fn commit(&mut self, transaction: Transaction) -> Result<CommitReceipt, ContractError>;
    fn submit_proposal(
        &mut self,
        request: &TrustedTaskRequest,
        proposal: Proposal,
    ) -> Result<ProposalRecord, ContractError>;
    fn advance(&mut self, request: AdvanceRequest) -> Result<AdvanceReceipt, ContractError>;
    fn branch(&mut self, request: BranchRequest) -> Result<BranchId, ContractError>;
    fn replay(&mut self, request: ReplayRequest) -> Result<Arc<dyn ReadSnapshot>, ContractError>;
}

/// Stable machine categories. Human-facing messages may be localized; callers
/// branch on code and structured details, never parse the localized message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    InvalidEncoding,
    DuplicateKey,
    UnknownField,
    SchemaMismatch,
    UnknownReference,
    UnknownResource,
    UnitMismatch,
    NumericRange,
    NonFiniteValue,
    NegativeStock,
    ConservationViolation,
    InvalidGeneticPath,
    BrokenLineage,
    DuplicateIdentity,
    InvalidOwnership,
    CapacityExceeded,
    InvalidTimeWindow,
    PrematureArrival,
    InvalidRngAddress,
    RandomCounterOverflow,
    UnsupportedOperation,
    UnsupportedModelDomain,
    InvalidCapability,
    Unauthorized,
    RulesetMismatch,
    SnapshotUnavailable,
    StaleRead,
    QueryEpochChanged,
    IdempotencyConflict,
    PreviewExpired,
    SolverDiverged,
    NeedsRefinement,
    ComputeBudgetExceeded,
    StorageUnavailable,
    PersistenceFailed,
    CorruptArchive,
    MissingContent,
    MigrationRequired,
    IncompatibleVersion,
    ModelTimeout,
    ModelRefusal,
    ModelIncomplete,
    InvalidProposal,
    Cancelled,
}

/// Retry classification is supplied by the trusted implementation, not by a model.
/// Recompute does not mean "retry unchanged until an illegal request succeeds".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryHint {
    DoNotRetry,
    RefreshSnapshot,
    RecomputeIntent,
    RefineRepresentation,
    ResumeWhenStorageAvailable,
    RetryExternalWithinBudget,
    RestoreCompatibleBuild,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractError {
    pub code: ErrorCode,
    pub recovery: RecoveryHint,
    pub message: String,
    pub object: Option<ObjectKey>,
    pub field_path: Option<String>,
    pub diagnostic: Option<ContentHash>,
}
