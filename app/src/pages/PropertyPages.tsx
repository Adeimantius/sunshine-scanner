import { type ComponentChildren, createContext } from "preact";
import { useContext, useEffect, useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { changesSince } from "../alerts";
import { AppLink, Async, Message, PageHead } from "../components";
import { Icon, Stat, StatusPill } from "../icons";
import { useLoad, usePageTitle } from "../hooks";
import {
  LOT_UNITS,
  MAX_ADDRESS,
  MAX_LABEL,
  MAX_LISTING_NUMBER,
  MAX_NOTE,
  MAX_OBSERVATION_NOTE,
  MAX_REASON,
  MAX_SOURCE_NAME,
  NONE,
  STATUS_OPTIONS,
  type Draft,
  type FieldKey,
  type LotUnit,
  type Problem,
  describeChange,
  describeObservation,
  detailsBody,
  draftFrom,
  emptyDraft,
  formatDay,
  formatFeet,
  formatLot,
  formatPrice,
  formatSqft,
  formatWhen,
  isWebAddress,
  kindLabel,
  listingNumberOf,
  lotShapeNote,
  methodLabel,
  newPropertyBody,
  noteBody,
  observationBody,
  whoEntered,
} from "../property";
import { type PropertyRoute, propertyPath } from "../router";
import type { Listing, NoteKind, Profile, PropertyDetail } from "../types";

// Copy on these pages is kept to labels and short errors. Why a rule exists lives in comments
// here and in `property.ts`, not in the interface.

interface Props {
  route: PropertyRoute;
  profiles: Profile[];
  /** The profile selected on this device. */
  me: string;
  navigate: (to: string) => void;
  /** Called after a visit is recorded, so the alerts count is read again. */
  onViewed: () => void;
}

export function PropertyPage({ route, profiles, me, navigate, onViewed }: Props) {
  if (route.kind === "new") return <NewProperty navigate={navigate} />;
  if (route.kind === "edit") return <EditProperty key={route.id} id={route.id} navigate={navigate} />;
  return <ViewProperty key={route.id} id={route.id} profiles={profiles} me={me} navigate={navigate} onViewed={onViewed} />;
}

// ---- pieces shared by the forms ----------------------------------------------------------------

/** Several forms can be open on one page, so each names its fields with its own prefix. */
const FormId = createContext("pf");

function useFieldId(key: FieldKey): string {
  return `${useContext(FormId)}-${key}`;
}

function Field({ id, label, error, children }: { id: string; label: string; error?: string; children: ComponentChildren }) {
  return (
    <div class="field">
      <label for={id}>{label}</label>
      {children}
      {error ? (
        <p class="error" id={`${id}-error`} role="alert">
          {error}
        </p>
      ) : null}
    </div>
  );
}

function TextField(props: {
  field: FieldKey;
  label: string;
  value: string;
  error?: string;
  onInput: (value: string) => void;
  inputMode?: "numeric" | "decimal" | "text" | "url";
  maxLength?: number;
  type?: "text" | "date";
  max?: string;
}) {
  const id = useFieldId(props.field);
  const shared = {
    id,
    value: props.value,
    autoComplete: "off",
    "aria-invalid": props.error ? ("true" as const) : undefined,
    "aria-describedby": props.error ? `${id}-error` : undefined,
    onInput: (e: Event) => props.onInput((e.target as HTMLInputElement).value),
  };
  return (
    <Field id={id} label={props.label} error={props.error}>
      {props.type === "date" ? (
        <input {...shared} type="date" max={props.max} />
      ) : (
        <input {...shared} type="text" inputMode={props.inputMode} maxLength={props.maxLength} spellcheck={false} />
      )}
    </Field>
  );
}

function TextArea(props: {
  field: FieldKey;
  label: string;
  value: string;
  error?: string;
  maxLength: number;
  onInput: (value: string) => void;
}) {
  const id = useFieldId(props.field);
  return (
    <Field id={id} label={props.label} error={props.error}>
      <textarea
        id={id}
        value={props.value}
        maxLength={props.maxLength}
        aria-invalid={props.error ? "true" : undefined}
        aria-describedby={props.error ? `${id}-error` : undefined}
        onInput={(e) => props.onInput((e.target as HTMLTextAreaElement).value)}
      />
    </Field>
  );
}

function SelectField(props: {
  field: FieldKey;
  label: string;
  value: string;
  error?: string;
  placeholder: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
}) {
  const id = useFieldId(props.field);
  return (
    <Field id={id} label={props.label} error={props.error}>
      <select
        id={id}
        value={props.value}
        aria-invalid={props.error ? "true" : undefined}
        aria-describedby={props.error ? `${id}-error` : undefined}
        onChange={(e) => props.onChange((e.target as HTMLSelectElement).value)}
      >
        <option value="">{props.placeholder}</option>
        {props.options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    </Field>
  );
}

/** A titled part of a form. A group, not a fieldset, so its title is an ordinary heading. */
function FormGroup({ id, title, children }: { id: string; title: string; children: ComponentChildren }) {
  const heading = `${useContext(FormId)}-${id}-heading`;
  return (
    <div class="form-group" role="group" aria-labelledby={heading}>
      <h2 id={heading}>{title}</h2>
      {children}
    </div>
  );
}

const FIELD_ORDER: FieldKey[] = [
  "address",
  "community",
  "postalCode",
  "pid",
  "lot",
  "lotFrontage",
  "lotDepth",
  "bedrooms",
  "bathrooms",
  "floorArea",
  "yearBuilt",
  "note",
  "sourceName",
  "observedOn",
  "sourceUrl",
  "listingNumber",
  "listingStatus",
  "askingPrice",
  "observationNote",
  "linkLabel",
  "linkUrl",
];

type Errors = Partial<Record<FieldKey, string>>;

function errorMap(problems: Problem[]): Errors {
  const out: Errors = {};
  for (const p of problems) out[p.field] ??= p.message;
  return out;
}

function focusFirst(prefix: string, problems: Problem[]): void {
  const first = FIELD_ORDER.find((k) => problems.some((p) => p.field === k));
  if (first) document.getElementById(`${prefix}-${first}`)?.focus();
}

function today(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Details that open to show a form, and only build it once opened. */
function LazyDetails({ summary, children, className }: { summary: string; children: ComponentChildren; className?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <details class={className} onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}>
      <summary>{summary}</summary>
      {open ? children : null}
    </details>
  );
}

// ---- add and edit -----------------------------------------------------------------------------

function NewProperty({ navigate }: { navigate: (to: string) => void }) {
  usePageTitle("Add property");
  const list = useLoad(() => api.properties(false));
  return (
    <>
      <PageHead title="Add property" />
      <Async result={list.result} onRetry={list.reload}>
        {(l) => (
          <PropertyForm
            mode="new"
            communities={l.communities}
            initial={emptyDraft()}
            cancelTo="/"
            navigate={navigate}
            onSave={async (draft) => {
              const read = newPropertyBody(draft);
              if ("problems" in read) return read.problems;
              const made = await api.createProperty(read.body);
              navigate(propertyPath(made.property.id));
              return null;
            }}
          />
        )}
      </Async>
    </>
  );
}

function EditProperty({ id, navigate }: { id: number; navigate: (to: string) => void }) {
  usePageTitle("Edit property");
  const detail = useLoad(() => api.property(id), String(id));
  const list = useLoad(() => api.properties(false));
  return (
    <Async result={detail.result} onRetry={detail.reload}>
      {(d) => (
        <>
          <PageHead title={d.property.address} />
          {d.property.archived_at ? (
            <Message kind="problem" title="Archived">
              <p>Restore it to edit.</p>
            </Message>
          ) : (
            <Async result={list.result} onRetry={list.reload}>
              {(l) => (
                <PropertyForm
                  mode="edit"
                  communities={l.communities}
                  initial={draftFrom(d.property)}
                  cancelTo={propertyPath(id)}
                  navigate={navigate}
                  onSave={async (draft) => {
                    const read = detailsBody(draft);
                    if ("problems" in read) return read.problems;
                    await api.updateProperty(id, read.body);
                    navigate(propertyPath(id));
                    return null;
                  }}
                />
              )}
            </Async>
          )}
        </>
      )}
    </Async>
  );
}

function PropertyForm({
  mode,
  communities,
  initial,
  cancelTo,
  navigate,
  onSave,
}: {
  mode: "new" | "edit";
  communities: { id: string; name: string }[];
  initial: Draft;
  cancelTo: string;
  navigate: (to: string) => void;
  /** Returns the problems found in the form, or null when it was saved. Throws on a server refusal. */
  onSave: (draft: Draft) => Promise<Problem[] | null>;
}) {
  const [draft, setDraft] = useState<Draft>(initial);
  const [errors, setErrors] = useState<Errors>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  function set<K extends keyof Draft>(key: K, value: Draft[K]) {
    setDraft((d) => ({ ...d, [key]: value }));
  }

  async function submit(e: Event) {
    e.preventDefault();
    setProblem(null);
    setBusy(true);
    try {
      const problems = await onSave(draft);
      if (problems) {
        setErrors(errorMap(problems));
        focusFirst("pf", problems);
      } else {
        setErrors({});
      }
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "Not saved. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <FormId.Provider value="pf">
      <form class="form property-form" onSubmit={submit} noValidate>
        <FormGroup id="where" title="Where">
          <TextField
            field="address"
            label="Address"
            value={draft.address}
            error={errors.address}
            maxLength={MAX_ADDRESS}
            onInput={(v) => set("address", v)}
          />
          <SelectField
            field="community"
            label="Community"
            value={draft.community}
            error={errors.community}
            placeholder="Choose"
            options={communities.map((c) => ({ value: c.id, label: c.name }))}
            onChange={(v) => set("community", v)}
          />
          <div class="field-row">
            <TextField
              field="postalCode"
              label="Postal"
              value={draft.postalCode}
              error={errors.postalCode}
              onInput={(v) => set("postalCode", v)}
            />
            <TextField
              field="pid"
              label="PID"
              value={draft.pid}
              error={errors.pid}
              inputMode="numeric"
              onInput={(v) => set("pid", v)}
            />
          </div>
        </FormGroup>

        {/* The lot and the house are different things with different sizes, so they are entered
            apart. Frontage times depth need not equal the lot: lots are often irregular. */}
        <FormGroup id="lot" title="Lot">
          <LotSize draft={draft} errors={errors} set={set} />
        </FormGroup>

        <FormGroup id="house" title="House">
          <div class="field-row">
            <TextField
              field="bedrooms"
              label="Beds"
              value={draft.bedrooms}
              error={errors.bedrooms}
              inputMode="numeric"
              onInput={(v) => set("bedrooms", v)}
            />
            <TextField
              field="bathrooms"
              label="Baths"
              value={draft.bathrooms}
              error={errors.bathrooms}
              inputMode="decimal"
              onInput={(v) => set("bathrooms", v)}
            />
            <TextField
              field="floorArea"
              label={"Floor (ft\u00b2)"}
              value={draft.floorArea}
              error={errors.floorArea}
              inputMode="numeric"
              onInput={(v) => set("floorArea", v)}
            />
            <TextField
              field="yearBuilt"
              label="Built"
              value={draft.yearBuilt}
              error={errors.yearBuilt}
              inputMode="numeric"
              onInput={(v) => set("yearBuilt", v)}
            />
          </div>
        </FormGroup>

        {/* Source, day and link are shared by the note and the listing's first sighting. */}
        {mode === "new" ? (
          <>
            <FormGroup id="source" title="Source">
              <TextArea
                field="note"
                label="Note"
                value={draft.note}
                error={errors.note}
                maxLength={MAX_NOTE}
                onInput={(v) => set("note", v)}
              />
              <div class="field-row">
                <TextField
                  field="sourceName"
                  label="Source"
                  value={draft.sourceName}
                  error={errors.sourceName}
                  maxLength={MAX_SOURCE_NAME}
                  onInput={(v) => set("sourceName", v)}
                />
                <TextField
                  field="observedOn"
                  label="Day"
                  type="date"
                  max={today()}
                  value={draft.observedOn}
                  error={errors.observedOn}
                  onInput={(v) => set("observedOn", v)}
                />
              </div>
              <TextField
                field="sourceUrl"
                label="Link"
                value={draft.sourceUrl}
                error={errors.sourceUrl}
                inputMode="url"
                onInput={(v) => set("sourceUrl", v)}
              />
            </FormGroup>

            {/* A listing is its own record mapped to the property, never a detail of it. */}
            <FormGroup id="listing" title="Listing">
              <div class="field-row">
                <TextField
                  field="listingNumber"
                  label="MLS #"
                  value={draft.listingNumber}
                  error={errors.listingNumber}
                  maxLength={MAX_LISTING_NUMBER}
                  onInput={(v) => set("listingNumber", v)}
                />
                <SelectField
                  field="listingStatus"
                  label="Status"
                  value={draft.listingStatus}
                  error={errors.listingStatus}
                  placeholder="Choose"
                  options={STATUS_OPTIONS}
                  onChange={(v) => set("listingStatus", v)}
                />
                <TextField
                  field="askingPrice"
                  label="Price ($)"
                  value={draft.askingPrice}
                  error={errors.askingPrice}
                  inputMode="numeric"
                  onInput={(v) => set("askingPrice", v)}
                />
              </div>
            </FormGroup>
          </>
        ) : null}

        {problem ? (
          <Message kind="problem">
            <p>{problem}</p>
          </Message>
        ) : null}

        <div class="actions">
          <button class="button" type="submit" disabled={busy}>
            {busy ? "Saving" : "Save"}
          </button>
          <AppLink to={cancelTo} navigate={navigate} class="link-button">
            Cancel
          </AppLink>
        </div>
      </form>
    </FormId.Provider>
  );
}

function LotSize({
  draft,
  errors,
  set,
}: {
  draft: Draft;
  errors: Errors;
  set: <K extends keyof Draft>(key: K, value: Draft[K]) => void;
}) {
  const id = useFieldId("lot");
  return (
    <>
      <Field id={id} label="Lot" error={errors.lot}>
        <div class="lot-input">
          <input
            id={id}
            type="text"
            inputMode="decimal"
            value={draft.lotValue}
            autoComplete="off"
            aria-invalid={errors.lot ? "true" : undefined}
            aria-describedby={errors.lot ? `${id}-error` : undefined}
            onInput={(e) => set("lotValue", (e.target as HTMLInputElement).value)}
          />
          <select
            aria-label="Unit"
            value={draft.lotUnit}
            onChange={(e) => set("lotUnit", (e.target as HTMLSelectElement).value as LotUnit)}
          >
            {LOT_UNITS.map((u) => (
              <option key={u.value} value={u.value}>
                {u.label}
              </option>
            ))}
          </select>
        </div>
      </Field>
      <div class="field-row">
        <TextField
          field="lotFrontage"
          label="Frontage (ft)"
          value={draft.lotFrontage}
          error={errors.lotFrontage}
          inputMode="numeric"
          onInput={(v) => set("lotFrontage", v)}
        />
        <TextField
          field="lotDepth"
          label="Depth (ft)"
          value={draft.lotDepth}
          error={errors.lotDepth}
          inputMode="numeric"
          onInput={(v) => set("lotDepth", v)}
        />
      </div>
    </>
  );
}

// ---- one property -----------------------------------------------------------------------------

function ViewProperty({
  id,
  profiles,
  me,
  navigate,
  onViewed,
}: {
  id: number;
  profiles: Profile[];
  me: string;
  navigate: (to: string) => void;
  onViewed: () => void;
}) {
  const detail = useLoad(() => api.property(id), String(id));
  const ready = detail.result.state === "ready";

  // Opening a property is recorded after it has loaded. The page was given the date of the visit
  // before this one, so it can say what changed since, and that date does not move while the page
  // is open.
  useEffect(() => {
    if (!ready) return;
    api.markViewed(id).then(onViewed, () => {});
  }, [id, ready]);

  return (
    <Async result={detail.result} onRetry={detail.reload}>
      {(d) => <PropertyView initial={d} profiles={profiles} me={me} navigate={navigate} />}
    </Async>
  );
}

function Fact({ label, children }: { label: string; children: ComponentChildren }) {
  return (
    <>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </>
  );
}

/**
 * What others recorded since this profile last opened the property. The date it last looked is
 * always shown. A property it has never opened says so instead of listing everything.
 */
function SinceSection({
  detail,
  lastViewed,
  me,
  profiles,
}: {
  detail: PropertyDetail;
  lastViewed: string | null;
  me: string;
  profiles: Profile[];
}) {
  const items = lastViewed === null ? [] : changesSince(detail, lastViewed, me);
  return (
    <section class="section since" aria-labelledby="since-heading">
      <h2 id="since-heading">Since you looked</h2>
      <p class="byline">{lastViewed === null ? "First visit" : `Last viewed ${formatWhen(lastViewed)}`}</p>
      {lastViewed === null ? null : items.length === 0 ? (
        <p class="none">{NONE}</p>
      ) : (
        <ol class="since-list">
          {items.map((i) => (
            <li key={i.key}>
              <p class="what">{i.text}</p>
              {i.detail ? <p class="why">{i.detail}</p> : null}
              <p class="who">
                <Byline who={whoEntered(i.by, "imported", profiles)} at={i.at} />
              </p>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}

/** A line saying who did something and when. */
function Byline({ who, at }: { who: string; at: string }) {
  return (
    <>
      {who} {"\u00b7"} {formatWhen(at)}
    </>
  );
}

export function PropertyView({
  initial,
  profiles,
  me,
  navigate,
}: {
  initial: PropertyDetail;
  profiles: Profile[];
  /** The profile selected on this device. Without one, nothing is said about what is new. */
  me?: string;
  navigate: (to: string) => void;
}) {
  const [detail, setDetail] = useState(initial);
  // When this profile last opened the property, from before this visit. Kept as it first arrived.
  const [lastViewed] = useState(initial.last_viewed_at);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reason, setReason] = useState("");
  const p = detail.property;
  const archived = p.archived_at !== null;
  const shape = lotShapeNote(p);
  usePageTitle(p.address);

  async function run(action: () => Promise<PropertyDetail>) {
    setBusy(true);
    setProblem(null);
    try {
      setDetail(await action());
      setReason("");
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "Failed. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <PageHead title={p.address} tag={archived ? "Archived" : undefined} lede={p.community_name} />

      {problem ? (
        <Message kind="problem">
          <p>{problem}</p>
        </Message>
      ) : null}

      {archived ? (
        <div class="actions spaced">
          <button type="button" class="button" disabled={busy} onClick={() => run(() => api.restoreProperty(p.id))}>
            {busy ? "Restoring" : "Restore"}
          </button>
          <span class="byline">
            <Byline who={whoEntered(p.archived_by, p.collection_method, profiles)} at={p.archived_at ?? ""} />
          </span>
        </div>
      ) : (
        <div class="actions spaced">
          <AppLink to={propertyPath(p.id, true)} navigate={navigate} class="button">
            Edit
          </AppLink>
          <AppLink to="/" navigate={navigate} class="link-button">
            Market
          </AppLink>
        </div>
      )}

      {me !== undefined && lastViewed !== undefined ? (
        <SinceSection detail={detail} lastViewed={lastViewed} me={me} profiles={profiles} />
      ) : null}

      <section class="section" aria-labelledby="details-heading">
        <h2 id="details-heading">Property</h2>

        <h3 class="subhead">Where</h3>
        <dl class="facts">
          <Fact label="Community">{p.community_name}</Fact>
          <Fact label="Postal">{p.postal_code ?? NONE}</Fact>
        </dl>

        {/* Lot and house are separate: their sizes are different things. Lot size is entered by
            hand, so it is shown beside any parcel-fabric area added later (PRD 6.10), not instead. */}
        <h3 class="subhead">Lot</h3>
        <dl class="facts">
          <Fact label="PID">{p.pid ?? NONE}</Fact>
          <Fact label="Lot">{formatLot(p.lot_size_sqft)}</Fact>
          <Fact label="Frontage">{formatFeet(p.lot_frontage_ft)}</Fact>
          <Fact label="Depth">
            {formatFeet(p.lot_depth_ft)}
            {shape ? (
              <span class="flag" title="Frontage \u00d7 depth differs from the lot">
                <Icon name="warn" /> {shape}
              </span>
            ) : null}
          </Fact>
        </dl>

        <h3 class="subhead">House</h3>
        <dl class="facts">
          <Fact label="Beds">{p.bedrooms ?? NONE}</Fact>
          <Fact label="Baths">{p.bathrooms ?? NONE}</Fact>
          <Fact label="Floor">{formatSqft(p.floor_area_sqft)}</Fact>
          <Fact label="Built">{p.year_built ?? NONE}</Fact>
        </dl>

        <h3 class="subhead">Record</h3>
        <dl class="facts">
          <Fact label="Method">{methodLabel(p.collection_method)}</Fact>
          <Fact label="Added">
            <Byline who={whoEntered(p.created_by, p.collection_method, profiles)} at={p.created_at} />
          </Fact>
          {p.updated_at !== p.created_at ? (
            <Fact label="Changed">
              <Byline who={whoEntered(p.updated_by, p.collection_method, profiles)} at={p.updated_at} />
            </Fact>
          ) : null}
        </dl>
      </section>

      {/* A listing happens to the property. A new price changes the listing, never the house or
          the lot. Days are when someone looked, and prices are asking prices. */}
      <section class="section" aria-labelledby="listings-heading">
        <h2 id="listings-heading">Listings</h2>
        {detail.listings.length === 0 ? (
          <p class="none">{NONE}</p>
        ) : (
          <ul class="listings">
            {detail.listings.map((l) => (
              <ListingCard
                key={l.id}
                listing={l}
                profiles={profiles}
                archived={archived}
                onChanged={setDetail}
                onMoved={(moved) => navigate(propertyPath(moved.property.id))}
                propertyId={p.id}
              />
            ))}
          </ul>
        )}
        {archived ? null : <AddListing propertyId={p.id} onAdded={setDetail} />}
      </section>

      <section class="section" aria-labelledby="sources-heading">
        <h2 id="sources-heading">Notes</h2>
        {detail.notes.length === 0 ? (
          <p class="none">{NONE}</p>
        ) : (
          <ul class="property-notes">
            {detail.notes.map((n) => (
              <li key={n.id}>
                <p class="note-kind">{kindLabel(n.kind)}</p>
                {n.kind === "reference" ? (
                  <p class="note-text">
                    {n.url && isWebAddress(n.url) ? (
                      <a href={n.url} target="_blank" rel="noreferrer noopener">
                        {n.body}
                      </a>
                    ) : (
                      n.body
                    )}
                  </p>
                ) : (
                  <p class="note-text">{n.body}</p>
                )}
                {n.url ? <p class="note-address">{n.url}</p> : null}
                <p class="note-meta">
                  {[
                    n.source_name,
                    n.observed_on ? formatDay(n.observed_on) : null,
                    whoEntered(n.created_by, n.collection_method, profiles),
                    methodLabel(n.collection_method),
                  ]
                    .filter(Boolean)
                    .join(" \u00b7 ")}
                </p>
              </li>
            ))}
          </ul>
        )}
        {archived ? null : <AddNote id={p.id} onAdded={setDetail} />}
      </section>

      <section class="section history" aria-labelledby="history-heading">
        <h2 id="history-heading">History</h2>
        <ol>
          {detail.changes.map((c) => {
            const said = describeChange(c);
            return (
              <li key={c.id}>
                <p class="what">{said.what}</p>
                {said.detail ? <p class="why">{said.detail}</p> : null}
                <p class="who">
                  <Byline who={whoEntered(c.profile_id, p.collection_method, profiles)} at={c.at} />
                </p>
              </li>
            );
          })}
        </ol>
      </section>

      {archived ? null : (
        <section class="section" aria-labelledby="archive-heading">
          <h2 id="archive-heading">Archive</h2>
          <details>
            <summary>Archive</summary>
            <div class="form archive-form">
              <Field id="archive-reason" label="Reason">
                <textarea
                  id="archive-reason"
                  value={reason}
                  maxLength={MAX_REASON}
                  onInput={(e) => setReason((e.target as HTMLTextAreaElement).value)}
                />
              </Field>
              <div class="actions">
                <button
                  type="button"
                  class="button is-secondary"
                  disabled={busy}
                  onClick={() => run(() => api.archiveProperty(p.id, reason))}
                >
                  {busy ? "Archiving" : "Archive"}
                </button>
              </div>
            </div>
          </details>
        </section>
      )}
    </>
  );
}

// ---- listings ---------------------------------------------------------------------------------

function ListingCard({
  listing: l,
  propertyId,
  profiles,
  archived,
  onChanged,
  onMoved,
}: {
  listing: Listing;
  propertyId: number;
  profiles: Profile[];
  archived: boolean;
  onChanged: (d: PropertyDetail) => void;
  onMoved: (d: PropertyDetail) => void;
}) {
  const now = l.current;
  return (
    <li class="listing">
      <h3>
        {l.listing_number ?? "No MLS #"}
        {now ? <StatusPill status={now.status} label={now.status_label} /> : null}
      </h3>
      {now ? (
        <p class="listing-now">
          <Stat icon="price" label="Price">
            {formatPrice(now.asking_price)}
          </Stat>
          <Stat icon="seen" label="Seen">
            {formatDay(now.observed_on)} {"\u00b7"} {now.source_name}
          </Stat>
          {now.source_url && isWebAddress(now.source_url) ? (
            <a class="stat" href={now.source_url} target="_blank" rel="noreferrer noopener">
              <Icon name="link" />
              Open
            </a>
          ) : null}
        </p>
      ) : null}
      <p class="note-meta">
        <Byline who={whoEntered(l.mapped_by, l.collection_method, profiles)} at={l.mapped_at} />
      </p>

      <ol class="observations">
        {l.observations.map((o) => {
          const said = describeObservation(o);
          return (
            <li key={o.id}>
              <p class={`what tone-${said.tone}`}>
                {said.tone === "down" || said.tone === "up" ? <Icon name={said.tone} size={12} /> : null}
                {said.text}
              </p>
              {said.detail ? <p class="why">{said.detail}</p> : null}
              {o.note ? <p class="why">{o.note}</p> : null}
              <p class="who">
                {formatDay(o.observed_on)} {"\u00b7"} {o.source_name} {"\u00b7"}{" "}
                {whoEntered(o.created_by, o.collection_method, profiles)}
              </p>
            </li>
          );
        })}
      </ol>

      {l.moves.length > 0 ? (
        <ul class="moves">
          {l.moves.map((m) => (
            <li key={m.id}>
              {m.from_address} {"\u2192"} {m.to_address} {"\u00b7"} <Byline who={whoEntered(m.profile_id, l.collection_method, profiles)} at={m.at} />
              {m.reason ? ` \u00b7 ${m.reason}` : ""}
            </li>
          ))}
        </ul>
      ) : null}

      {archived ? null : (
        <div class="listing-actions">
          <LazyDetails summary="Add sighting">
            <ObserveForm listing={l} onSaved={onChanged} />
          </LazyDetails>
          <LazyDetails summary="Move">
            <MoveForm listing={l} propertyId={propertyId} onMoved={onMoved} />
          </LazyDetails>
        </div>
      )}
    </li>
  );
}

interface SeenFields {
  status: string;
  askingPrice: string;
  observedOn: string;
  sourceName: string;
  sourceUrl: string;
  note: string;
}

const NO_SIGHTING: SeenFields = { status: "", askingPrice: "", observedOn: "", sourceName: "", sourceUrl: "", note: "" };

/** The fields that say what was seen on a listing: used when adding a listing and when seeing it again. */
function SeenFieldset({
  f,
  errors,
  set,
}: {
  f: SeenFields;
  errors: Errors;
  set: (key: keyof SeenFields, value: string) => void;
}) {
  return (
    <>
      <div class="field-row">
        <SelectField
          field="listingStatus"
          label="Status"
          value={f.status}
          error={errors.listingStatus}
          placeholder="Choose"
          options={STATUS_OPTIONS}
          onChange={(v) => set("status", v)}
        />
        <TextField
          field="askingPrice"
          label="Price ($)"
          value={f.askingPrice}
          error={errors.askingPrice}
          inputMode="numeric"
          onInput={(v) => set("askingPrice", v)}
        />
      </div>
      <div class="field-row">
        <TextField
          field="observedOn"
          label="Day"
          type="date"
          max={today()}
          value={f.observedOn}
          error={errors.observedOn}
          onInput={(v) => set("observedOn", v)}
        />
        <TextField
          field="sourceName"
          label="Source"
          value={f.sourceName}
          error={errors.sourceName}
          maxLength={MAX_SOURCE_NAME}
          onInput={(v) => set("sourceName", v)}
        />
      </div>
      <TextField
        field="sourceUrl"
        label="Link"
        value={f.sourceUrl}
        error={errors.sourceUrl}
        inputMode="url"
        onInput={(v) => set("sourceUrl", v)}
      />
      <TextField
        field="observationNote"
        label="Note"
        value={f.note}
        error={errors.observationNote}
        maxLength={MAX_OBSERVATION_NOTE}
        onInput={(v) => set("note", v)}
      />
    </>
  );
}

function useSeenForm(initial: SeenFields) {
  const [f, setF] = useState<SeenFields>(initial);
  const [errors, setErrors] = useState<Errors>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  return {
    f,
    errors,
    problem,
    busy,
    done,
    set(key: keyof SeenFields, value: string) {
      setF((x) => ({ ...x, [key]: value }));
      setDone(false);
    },
    setErrors,
    setProblem,
    setBusy,
    setDone,
    reset() {
      setF(initial);
    },
  };
}

/** The current state of a listing is its newest day, so an older sighting typed later is history. */
function ObserveForm({ listing, onSaved }: { listing: Listing; onSaved: (d: PropertyDetail) => void }) {
  const prefix = `seen-${listing.id}`;
  const s = useSeenForm({
    ...NO_SIGHTING,
    sourceName: listing.current?.source_name ?? "",
    sourceUrl: listing.current?.source_url ?? "",
  });

  async function submit(e: Event) {
    e.preventDefault();
    s.setProblem(null);
    s.setDone(false);
    const read = observationBody(s.f);
    if ("problems" in read) {
      s.setErrors(errorMap(read.problems));
      focusFirst(prefix, read.problems);
      return;
    }
    s.setErrors({});
    s.setBusy(true);
    try {
      onSaved(await api.observeListing(listing.id, read.body));
      s.reset();
      s.setDone(true);
    } catch (err) {
      s.setProblem(err instanceof ApiError ? err.message : "Not saved. Try again.");
    } finally {
      s.setBusy(false);
    }
  }

  return (
    <FormId.Provider value={prefix}>
      <form class="form property-form" onSubmit={submit} noValidate>
        <SeenFieldset f={s.f} errors={s.errors} set={s.set} />
        {s.problem ? (
          <Message kind="problem">
            <p>{s.problem}</p>
          </Message>
        ) : null}
        <div class="actions">
          <button class="button" type="submit" disabled={s.busy}>
            {s.busy ? "Saving" : "Save"}
          </button>
          {s.done ? (
            <span role="status" class="status is-good">
              Saved
            </span>
          ) : null}
        </div>
      </form>
    </FormId.Provider>
  );
}

function AddListing({ propertyId, onAdded }: { propertyId: number; onAdded: (d: PropertyDetail) => void }) {
  const [number, setNumber] = useState("");
  const s = useSeenForm(NO_SIGHTING);

  async function submit(e: Event) {
    e.preventDefault();
    s.setProblem(null);
    s.setDone(false);
    const numberRead = listingNumberOf(number);
    const read = observationBody(s.f);
    const problems: Problem[] = [
      ...("problem" in numberRead ? [numberRead.problem] : []),
      ...("problems" in read ? read.problems : []),
    ];
    if (problems.length > 0 || "problems" in read || "problem" in numberRead) {
      s.setErrors(errorMap(problems));
      focusFirst("listing", problems);
      return;
    }
    s.setErrors({});
    s.setBusy(true);
    try {
      onAdded(await api.addListing(propertyId, { listing_number: numberRead.number, observation: read.body }));
      s.reset();
      setNumber("");
      s.setDone(true);
    } catch (err) {
      s.setProblem(err instanceof ApiError ? err.message : "Not saved. Try again.");
    } finally {
      s.setBusy(false);
    }
  }

  return (
    <LazyDetails summary="Add listing" className="add-listing">
      <FormId.Provider value="listing">
        <form class="form property-form" onSubmit={submit} noValidate>
          <TextField
            field="listingNumber"
            label="MLS #"
            value={number}
            error={s.errors.listingNumber}
            maxLength={MAX_LISTING_NUMBER}
            onInput={(v) => {
              setNumber(v);
              s.setDone(false);
            }}
          />
          <SeenFieldset f={s.f} errors={s.errors} set={s.set} />
          {s.problem ? (
            <Message kind="problem">
              <p>{s.problem}</p>
            </Message>
          ) : null}
          <div class="actions">
            <button class="button" type="submit" disabled={s.busy}>
              {s.busy ? "Saving" : "Save"}
            </button>
            {s.done ? (
              <span role="status" class="status is-good">
                Saved
              </span>
            ) : null}
          </div>
        </form>
      </FormId.Provider>
    </LazyDetails>
  );
}

/** For a listing mapped to the wrong property. Its sightings go with it and the move is kept. */
function MoveForm({
  listing,
  propertyId,
  onMoved,
}: {
  listing: Listing;
  propertyId: number;
  onMoved: (d: PropertyDetail) => void;
}) {
  const list = useLoad(() => api.properties(false));
  const [target, setTarget] = useState("");
  const [reason, setReason] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const id = `move-${listing.id}`;

  async function submit(e: Event) {
    e.preventDefault();
    setProblem(null);
    if (target === "") {
      setProblem("Choose a property.");
      document.getElementById(`${id}-target`)?.focus();
      return;
    }
    setBusy(true);
    try {
      onMoved(await api.moveListing(listing.id, Number(target), reason));
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "Not moved. Try again.");
      setBusy(false);
    }
  }

  return (
    <Async result={list.result} onRetry={list.reload}>
      {(l) => {
        const others = l.properties.filter((p) => p.id !== propertyId);
        if (others.length === 0) return <p class="none">{NONE}</p>;
        return (
          <form class="form" onSubmit={submit} noValidate>
            <Field id={`${id}-target`} label="To">
              <select id={`${id}-target`} value={target} onChange={(e) => setTarget((e.target as HTMLSelectElement).value)}>
                <option value="">Choose</option>
                {others.map((p) => (
                  <option key={p.id} value={String(p.id)}>
                    {p.address} ({p.community_name})
                  </option>
                ))}
              </select>
            </Field>
            <Field id={`${id}-reason`} label="Reason">
              <textarea
                id={`${id}-reason`}
                value={reason}
                maxLength={MAX_REASON}
                onInput={(e) => setReason((e.target as HTMLTextAreaElement).value)}
              />
            </Field>
            {problem ? (
              <Message kind="problem">
                <p>{problem}</p>
              </Message>
            ) : null}
            <div class="actions">
              <button class="button is-secondary" type="submit" disabled={busy}>
                {busy ? "Moving" : "Move"}
              </button>
            </div>
          </form>
        );
      }}
    </Async>
  );
}

// ---- notes ------------------------------------------------------------------------------------

/** Notes are append-only: a mistake is answered with a newer note. */
function AddNote({ id, onAdded }: { id: number; onAdded: (d: PropertyDetail) => void }) {
  const [kind, setKind] = useState<NoteKind>("source_note");
  const [fields, setFields] = useState({ note: "", sourceName: "", observedOn: "", linkLabel: "", linkUrl: "" });
  const [errors, setErrors] = useState<Errors>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);

  function set(key: keyof typeof fields, value: string) {
    setFields((f) => ({ ...f, [key]: value }));
    setDone(false);
  }

  async function submit(e: Event) {
    e.preventDefault();
    setProblem(null);
    setDone(false);
    const read = noteBody({ kind, ...fields });
    if ("problems" in read) {
      setErrors(errorMap(read.problems));
      focusFirst("note", read.problems);
      return;
    }
    setErrors({});
    setBusy(true);
    try {
      onAdded(await api.addPropertyNote(id, read.body));
      setFields({ note: "", sourceName: "", observedOn: "", linkLabel: "", linkUrl: "" });
      setDone(true);
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "Not saved. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <details class="add-note">
      <summary>Add note</summary>
      <FormId.Provider value="note">
        <form class="form property-form" onSubmit={submit} noValidate>
          <fieldset class="rules">
            <legend class="visually-hidden">Type</legend>
            <label class="choice">
              <input type="radio" name="note-kind" checked={kind === "source_note"} onChange={() => setKind("source_note")} />
              <span>Note</span>
            </label>
            <label class="choice">
              <input type="radio" name="note-kind" checked={kind === "reference"} onChange={() => setKind("reference")} />
              <span>Link</span>
            </label>
          </fieldset>

          {kind === "source_note" ? (
            <TextArea
              field="note"
              label="Note"
              value={fields.note}
              error={errors.note}
              maxLength={MAX_NOTE}
              onInput={(v) => set("note", v)}
            />
          ) : (
            <>
              <TextField
                field="linkLabel"
                label="Label"
                value={fields.linkLabel}
                error={errors.linkLabel}
                maxLength={MAX_LABEL}
                onInput={(v) => set("linkLabel", v)}
              />
              <TextField
                field="linkUrl"
                label="Link"
                value={fields.linkUrl}
                error={errors.linkUrl}
                inputMode="url"
                onInput={(v) => set("linkUrl", v)}
              />
            </>
          )}

          <div class="field-row">
            <TextField
              field="observedOn"
              label="Day"
              type="date"
              max={today()}
              value={fields.observedOn}
              error={errors.observedOn}
              onInput={(v) => set("observedOn", v)}
            />
            <TextField
              field="sourceName"
              label="Source"
              value={fields.sourceName}
              error={errors.sourceName}
              maxLength={MAX_SOURCE_NAME}
              onInput={(v) => set("sourceName", v)}
            />
          </div>

          {problem ? (
            <Message kind="problem">
              <p>{problem}</p>
            </Message>
          ) : null}
          <div class="actions">
            <button class="button" type="submit" disabled={busy}>
              {busy ? "Saving" : "Save"}
            </button>
            {done ? (
              <span role="status" class="status is-good">
                Saved
              </span>
            ) : null}
          </div>
        </form>
      </FormId.Provider>
    </details>
  );
}
