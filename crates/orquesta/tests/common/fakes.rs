//! The fake executables of the test world: docker, claude, curl, opencode and markitdown, as shell
//! scripts that `bin()` writes once per test binary.

// Records its arguments and runs whatever follows the image name, as if it were the container.
// `image inspect` answers that the image exists; networks and service containers do not.
pub const FAKE_DOCKER: &str = r#"#!/bin/sh
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> docker.log
if [ "$1" = inspect ] && [ "$2" = -f ]; then
  if [ -n "$FAKE_FINGERPRINT" ]; then printf '%s\n' "$FAKE_FINGERPRINT"; exit 0; fi
  exit 1
fi
case "$1 $2" in
  "network inspect"|"container inspect") [ -n "$FAKE_FINGERPRINT" ] && exit 0; exit 1 ;;
esac
if [ "$1" = image ]; then
  case "$3" in orquesta-project-*) [ -f "img-$3" ]; exit $? ;; esac
  exit 0
fi
if [ "$1" = build ]; then
  if [ -n "$FAKE_BAD_BUILD" ]; then printf '%s\n' "$FAKE_BAD_BUILD" >&2; exit 1; fi
  while [ $# -gt 0 ]; do [ "$1" = -t ] && touch "img-$2"; shift; done
  exit 0
fi
if [ "$1" = ps ] && [ "$2" = -q ]; then
  case "$*" in *"label=orquesta.step="*) echo cont-paso ;; *"label=orquesta.job="*) echo cont-huerfano ;; esac
  exit 0
fi
if [ "$1" = kill ]; then exit 0; fi
if [ "$1" = run ] && [ -n "$FAKE_BAD_RUN" ]; then
  printf '%s\n' "$FAKE_BAD_RUN" >&2
  exit 1
fi
# Like docker: the agent runs in the folder mounted at the working path (`-w`): the project at its own
# path, or another folder (the run's space). What the test records (calls, sessions) goes to the
# test's folder: it is not project content.
FAKE_ROOT=$(pwd); export FAKE_ROOT
w=""; prev=""
for a in "$@"; do [ "$prev" = -w ] && w="$a"; prev="$a"; done
prev=""
# A folder mounted over a path inside the project (a reviewer's report folder): the agent writes there
# and not in the project. The fake agent reads this list to do the same.
FAKE_REDIRECTS=""
for a in "$@"; do
  if [ "$prev" = -v ] && [ -n "$w" ]; then
    origen="${a%%:*}"; resto="${a#*:}"; destino="${resto%%:*}"
    [ "$destino" = "$w" ] && cd "$origen"
    case "$destino" in "$w"/*) [ "$origen" != "$destino" ] && FAKE_REDIRECTS="$FAKE_REDIRECTS $destino=$origen" ;; esac
  fi
  prev="$a"
done
export FAKE_REDIRECTS
while [ $# -gt 0 ]; do
  case "$1" in orquesta-agents|orquesta-project-*) shift; break ;; esac
  shift
done
# With a meter, the real container starts the socat bridge first (`sh -c SCRIPT sh program`): not here.
if [ "$1" = sh ] && [ "$2" = -c ] && [ "$4" = sh ]; then shift 4; fi
exec "$@"
"#;

// Imitates `claude -p … --output-format stream-json`: if the prompt asks to write a review, it writes
// it with one finding; if it asks to fix, it answers that finding. It records each call to verify
// which session is resumed. FAKE_REJECTION=1 reports a denied permission; FAKE_BAD_REVIEW=1 writes
// the review badly until it is asked to fix it; FAKE_REVIEW_NOTHING=1 ends without writing it; FAKE_NEEDS=<yaml> leaves the author's `needs.yaml`; FAKE_REVIEW_FILES=<paths> fills the review's `Files.` line;
// FAKE_BAD_ANSWER=1 never answers correctly.
// FAKE_COST is the accumulated cost of the session it reports; FAKE_SHUTDOWN=1 exits without a
// `result` line, as when the computer is shut down mid-run. PRODUCE writes `docs/x.md`. If the prompt
// names a `proposal.md`, it writes it (without `## What it costs` when FAKE_BAD_PROPOSAL=1, until it
// is asked to fix it; if the prompt asks for `## What others would miss`, it writes it as a map, with
// that section empty if bad); if it names a `judgment.md`, it judges each `## a / b` pair of the prompt
// with FAKE_VERDICT (distinct by default).
// PROPOSE_STRUCTURE writes FAKE_STRUCTURE into the `…/structure.yaml` the prompt names;
// WRITE_DELIVERABLE writes `README.md` into the deliverable the prompt names, without `## Flow` and
// citing an RF-02 that does not exist if FAKE_BAD_DELIVERABLE=1. If the prompt names a
// `.orquesta-proposal/…/combination.yaml`, it writes FAKE_COMBINATION there.
// If it names a `…/map.yaml`, it writes FAKE_MAP or one that complies, with two areas to research
// (an empty one with FAKE_BAD_MAP=1, until it is asked to fix it); if it names a `…/findings.md`,
// it writes three findings: one citing FAKE_QUOTE (or "pays per month") from `brief.md`, another citing
// a link, and one about a person. `FAKE_NO_FINDINGS=<area>` does not write that one.
// If the prompt names a `…/proposal/` for preparation, it writes there Dockerfile, services.yaml
// (FAKE_SERVICES_PROPOSAL or `[]`), `baselines.yaml` (with FAKE_BAD_PREPARATION=1, `intentos: 0` until
// it is asked to fix it) and `why.md`. If it names a `…/grow/<step>.yaml`, it writes FAKE_GROW
// once per step (only for FAKE_GROW_STEP if set; with FAKE_BAD_GROW=1, `steps: not-a-list`
// always).
// With MANY_TOOLS in the task, it emits 5 `tool_use` and waits 4 s before the result.
// With FAKE_WAIT_PAUSE=<dir>, before the result it touches `<dir>/listo` and waits for `<dir>/seguir`.
pub const FAKE_CLAUDE: &str = r###"#!/bin/sh
# The prompt arrives on stdin: orquesta's `Command` no longer passes it as an argument. It is rebuilt
# as the second argument so the rest of the fake keeps reading it from `$2` and records it the same way.
if [ $# -ge 2 ]; then
  primero="$1"
  segundo="$2"
  case "$segundo" in --*) segundo=$(cat) ;; esac
  shift 2
  set -- "$primero" "$segundo" "$@"
fi
printf '%s\n' "$(printf '%s' "$*" | tr '\n' ' ')" >> "${FAKE_ROOT:-.}/llamadas.log"
# With FAKE_CALL_PROVIDER, it talks to the provider through the host's meter, with the real curl: the
# tests' one is the research fake. Without the container's socat bridge, it goes straight to the socket
# (same path as in the container) with the secret that ANTHROPIC_BASE_URL carries.
if [ -n "$FAKE_CALL_PROVIDER" ] && [ -n "$ANTHROPIC_BASE_URL" ]; then
  /usr/bin/curl -sS -N --unix-socket "$ORQUESTA_METER_SOCK" -X POST "http://meter/${ANTHROPIC_BASE_URL#*:*:*/}/v1/messages" -H 'content-type: application/json' --data '{"model":"claude-opus-5-5","stream":true}' > /dev/null 2>&1
fi
ses="ses-author"
if [ -n "$FAKE_SINGLE_SESSION" ]; then
  ses="ses-$$"
  printf '%s\n' "$ses $(printf '%s' "$2" | tr '\n' ' ')" >> "${FAKE_ROOT:-.}/sesiones.log"
fi
# A test DAG: A and B can only finish if the other one also started; C requires both to have finished.
if [ -n "$FAKE_DAG" ]; then
  case "$2" in
    *TASK_A*)
      touch "$FAKE_DAG/a-start"
      i=0
      while [ ! -f "$FAKE_DAG/b-start" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i+1)); done
      [ -f "$FAKE_DAG/b-start" ] || exit 9
      [ -n "$FAKE_DAG_PAUSE" ] && touch "$FAKE_DAG_PAUSE"
      touch "$FAKE_DAG/a-done" ;;
    *TASK_B*)
      touch "$FAKE_DAG/b-start"
      i=0
      while [ ! -f "$FAKE_DAG/a-start" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i+1)); done
      [ -f "$FAKE_DAG/a-start" ] || exit 9
      [ -n "$FAKE_DAG_PAUSE" ] && touch "$FAKE_DAG_PAUSE"
      [ -n "$FAKE_DAG_FAILS" ] && exit 10
      touch "$FAKE_DAG/b-done" ;;
    *TASK_C*)
      [ -f "$FAKE_DAG/a-done" ] && [ -f "$FAKE_DAG/b-done" ] || exit 8
      touch "$FAKE_DAG/c-start" ;;
  esac
fi
# A serial barrier: the short one can only run after the long one finishes.
if [ -n "$FAKE_SERIAL" ]; then
  case "$2" in
    *TASK_LONG*) sleep 1; touch "$FAKE_SERIAL/a-done" ;;
    *TASK_SHORT*) [ -f "$FAKE_SERIAL/a-done" ] || exit 8; touch "$FAKE_SERIAL/b-start" ;;
  esac
fi
# A DAG that checks the dynamic queue: C can only start while A is still asleep.
if [ -n "$FAKE_ORDER" ]; then
  case "$2" in
    *TASK_LONG*) touch "$FAKE_ORDER/a-start"; sleep 1; touch "$FAKE_ORDER/a-done" ;;
    *TASK_SHORT*) touch "$FAKE_ORDER/b-start"; touch "$FAKE_ORDER/b-done" ;;
    *TASK_JOIN*)
      [ ! -f "$FAKE_ORDER/a-done" ] || exit 8
      [ -f "$FAKE_ORDER/b-done" ] || exit 7
      touch "$FAKE_ORDER/c-start" ;;
  esac
fi
pd=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/proposal\)/`.*|\1|p' | head -1)
if [ -n "$pd" ]; then
  mkdir -p "$pd"
  if [ -n "$FAKE_SLOW_PREPARATION" ]; then touch "$FAKE_SLOW_PREPARATION"; sleep 1; fi
  printf 'FROM orquesta-agents\n' > "$pd/Dockerfile"
  printf '%s\n' "${FAKE_SERVICES_PROPOSAL:-[]}" > "$pd/services.yaml"
  if [ -n "$FAKE_BAD_PREPARATION" ] && ! printf '%s' "$2" | grep -q 'does not have the requested'; then
    printf 'attempts: 0\n' > "$pd/baselines.yaml"
  else
    printf "checks:\n  - { name: preparacion, command: 'true' }\n" > "$pd/baselines.yaml"
  fi
  printf 'I read the repo.\n' > "$pd/why.md"
fi
r=$(printf '%s\n' "$2" | sed -n 's/.*`\(\.orquesta[^`]*\/review\.md\)`.*/\1/p' | head -1)
res="wrote docs/x.md"
# Simulates the person deciding something while the catch-up step runs.
case "$2" in *"News reached this job"*) [ -n "$FAKE_DURING_CATCH_UP" ] && sh -c "$FAKE_DURING_CATCH_UP" ;; esac
case "$2" in
  *"Its review is in"*) res="1. applied: era cierto"; r="" ;;
  *"Your answer does not have"*) res="1. applied: era cierto" ;;
esac
case "$2" in
  *"The project's baselines do not pass"*)
    [ -n "$FAKE_FAILS_RETRY" ] && { echo "no credential" >&2; exit 1; }
    [ -n "$FAKE_BASELINES_STUBBORN" ] || touch arreglado ;;
esac
[ -n "$FAKE_BAD_ANSWER" ] && [ "$res" != "wrote docs/x.md" ] && res="I fixed everything"
[ -n "$FAKE_REVIEW_NOTHING" ] && r=""
# A report folder mounted over the project path receives what the agent writes there.
if [ -n "$r" ]; then
  full="$PWD/$r"
  for pair in $FAKE_REDIRECTS; do
    b="${pair%%=*}"; src="${pair#*=}"
    case "$full" in "$b"/*) r="$src/${full#"$b"/}" ;; esac
  done
fi
if [ -n "$r" ]; then
  if [ -n "$FAKE_BAD_REVIEW" ] && ! printf '%s' "$2" | grep -q 'does not have the requested'; then
    echo "## 1. Missing X" > "$r"
  else
    printf '## 1. Missing X\n**Evidence.** a\n**Consequence.** b\n**What to change.** c\n**Environment.** d\n**Files.** %s\n' "${FAKE_REVIEW_FILES:-none}" > "$r"
  fi
fi
pr=$(printf '%s\n' "$2" | sed -n 's/.*`\(\.orquesta-divergence[^`]*\/proposal\.md\)`.*/\1/p' | head -1)
if [ -n "$pr" ]; then
  costo='## What it costs\nPoco.\n'
  [ -n "$FAKE_BAD_PROPOSAL" ] && ! printf '%s' "$2" | grep -q 'does not have the requested' && costo=''
  printf "## Approach\nOtro.\n## What changes\nTodo.\n${costo}## When it fits\nHoy.\n" > "$pr"
  if printf '%s' "$2" | grep -q '## What others would miss'; then
    otro='The client'"'"'s blog.\n'
    [ -n "$FAKE_BAD_PROPOSAL" ] && ! printf '%s' "$2" | grep -q 'does not have the requested' && otro=''
    printf "## Areas\n- regulation\n## What others would miss\n${otro}" > "$pr"
  fi
  # Simulates someone asking to pause or stop while this approach runs.
  [ -n "$FAKE_PAUSE" ] && touch "$FAKE_PAUSE"
  [ -n "$FAKE_STOP" ] && touch "$FAKE_STOP"
fi
j=$(printf '%s\n' "$2" | sed -n 's/.*`\(\.orquesta-divergence[^`]*\/judgment\.md\)`.*/\1/p' | head -1)
if [ -n "$j" ]; then
  printf '%s\n' "$2" | grep '^## .* / ' | while IFS= read -r par; do
    printf '%s\n**Difference.** otra idea\n**Verdict.** %s\n\n' "$par" "${FAKE_VERDICT:-distinct}"
  done > "$j"
fi
case "$2" in
  *TASK_GATE_A*) mkdir -p .orquesta-a && printf '# Salida\nlista\n' > .orquesta-a/salida.md ;;
  *WRITE_INSTRUMENT*) printf '%s\n' "$FAKE_MANIFEST" > .orquesta-instrument/instrument.yaml ;;
esac
if [ -z "$FAKE_NO_CHANGES" ]; then
  case "$2" in *IMPLEMENT*) touch hecho.txt ;; esac
  case "$2" in *PRODUCE*) mkdir -p docs && printf '# Design\none\n' > docs/x.md ;; esac
  case "$2" in *CHANGE_NESTED*) mkdir -p repos/x && printf 'two\n' > repos/x/f ;; esac
  case "$2" in *DELETE_TRACKED*) rm -f a.txt ;; esac
fi
case "$2" in WRITE_FOREIGN_OUTPUT*) mkdir -p .orquesta-research/ajena && printf 'x\n' > .orquesta-research/ajena/findings.md ;; esac
case "$2" in *WRITE_ANSWER*) mkdir -p .orquesta-answer && printf '# Answer\nIt bills monthly.\n' > .orquesta-answer/answer.md ;; esac
case "$2" in *ENLACE_AFUERA*) ln -s /etc/passwd x ;; esac
case "$2" in *WRITE_INTERNALS*) mkdir -p .orquesta-map .orquesta-divergence && printf 'x\n' > .orquesta-map/map.yaml && printf 'x\n' > .orquesta-divergence/x ;; esac
case "$2" in
  *PROPOSE_STRUCTURE*|*"Your structure in"*)
    e=$(printf '%s\n' "$2" | sed -n 's/.*`\([^`]*\/structure\.yaml\)`.*/\1/p' | head -1)
    mkdir -p "$(dirname "$e")" && printf '%s\n' "$FAKE_STRUCTURE" > "$e" ;;
  *WRITE_DELIVERABLE*)
    en=$(printf '%s\n' "$2" | sed -n 's/.*file by file, in `\([^`]*\)`.*/\1/p' | head -1)
    mkdir -p "$en"
    if [ -n "$FAKE_BAD_DELIVERABLE" ]; then
      printf '# Design\n\n## Functional\n\n- RF-01: leer, como pide RF-02.\n' > "$en/README.md"
    else
      printf '# Design\n\n## Functional\n\n- RF-01: leer.\n\n## Flow\n\n```mermaid\ngraph TD; A-->B\n```\n' > "$en/README.md"
    fi ;;
esac
c=$(printf '%s\n' "$2" | sed -n 's/.*`\(\.orquesta-proposal\/[^`]*\/combination\.yaml\)`.*/\1/p' | head -1)
[ -n "$c" ] && printf '%s\n' "$FAKE_COMBINATION" > "$c"
m=$(printf '%s\n' "$2" | sed -n 's/.*`\([^`]*\/map\.yaml\)`.*/\1/p' | head -1)
if [ -n "$m" ]; then
  if [ -n "$FAKE_BAD_MAP" ] && ! printf '%s' "$2" | grep -q 'does not have the requested'; then
    printf 'areas: []\n' > "$m"
  else
    printf '%s\n' "${FAKE_MAP:-areas:
  - name: business
    decision: research
    questions: [who pays]
  - name: users
    decision: research
    questions: [who uses it]
  - name: competition
    decision: not_applicable
    why: it is internal
  - name: regulation
    decision: not_applicable
    why: there is no rule
  - name: technology
    decision: not_applicable
    why: already known
  - name: deployment
    decision: not_applicable
    why: runs locally}" > "$m"
  fi
fi
h=$(printf '%s\n' "$2" | sed -n 's/.*`\([^`]*\/findings\.md\)`.*/\1/p' | head -1)
if [ -n "$h" ] && { [ -z "$FAKE_NO_FINDINGS" ] || ! printf '%s' "$h" | grep -q "/$FAKE_NO_FINDINGS/"; }; then
  printf '## H-1. The brief\n**Finding.** Charges monthly.\n**Source.** `brief.md`\n**Quote.** "%s"\n\n## H-2. The norm\n**Finding.** Notice must be given.\n**Source.** https://example.test/norm\n**Quote.** "prior notice"\n\n## H-3. The manager\n**Finding.** They cut off after 30 days.\n**Source.** person: Ana Gómez (representative)\n' "${FAKE_QUOTE:-pays per month}" > "$h"
fi
# The session is announced before asking: a cut must also be resumable.
echo "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"$ses\"}"
pd_preg=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/questions/[^`]*/\)`.*|\1|p' | head -1)
if [ -n "$FAKE_QUESTION" ] && { [ -z "$FAKE_QUESTION_IF" ] || printf '%s' "$2" | grep -q "$FAKE_QUESTION_IF"; }; then
  if [ -z "$pd_preg" ]; then
    # The prompt does not name the directory yet: the newest one is that of the step that is running.
    pd_preg=$(find "${ORQUESTA_HOME:-.orquesta}/projects/$(sed -n 's/^id: //p' .orquesta/project.yaml 2>/dev/null)" -type d -path '*/questions/*' -printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1 | cut -d' ' -f2-)
  fi
  if [ -n "$pd_preg" ]; then
    mkdir -p "$pd_preg"
    if [ "$FAKE_QUESTION" = discoverable ]; then
      printf '%s\n' '- id: Q-1' '  question: "What GPA does the regulation require?"' '  level: short' '  depends: "the requirements"' '  is_discovered: "the scholarship regulation"' > "$pd_preg/questions.yaml"
    elif [ "$FAKE_QUESTION" = short ]; then
      if [ -n "$FAKE_BROKEN_QUESTION" ]; then
        printf 'questions: [\n' > "$pd_preg/questions.yaml"
        sleep 3
      fi
      printf '%s\n' '- id: Q-1' '  question: "Are snapshots saved?"' '  level: short' '  depends: "the notes model"' > "$pd_preg/questions.yaml"
      # An author's short question waits for the watchdog to kill the step; the reviewer never cuts off.
      case "$2" in
        *"You are an independent reviewer."*|*"Write your review to"*) ;;
        *) [ -z "$FAKE_QUESTION_NO_WAIT" ] && sleep 30 ;;
      esac
    elif [ "$FAKE_QUESTION" = partial ]; then
      printf '%s\n' '- id: Q-1' '  question: "Are snapshots saved?"' '  level: partial' '  depends: "the notes model"' > "$pd_preg/questions.yaml"
    elif [ "$FAKE_QUESTION" = answers ]; then
      printf '%s\n' '- id: Q-1' '  question: "What GPA does the scholarship ask for?"' '  level: partial' '  depends: "the requirements"' '  answers: "Juan Manuel, from student welfare"' > "$pd_preg/questions.yaml"
    elif [ "$FAKE_QUESTION" = inherited ] || [ "$FAKE_QUESTION" = inherited_reviewer ]; then
      # Declares the own level of Q-1 of origin `t1` (FAKE_LEVEL, `partial` by default): the author
      # in `inherited`, the reviewer in `inherited_reviewer`.
      case "$2" in
        *"You are an independent reviewer."*|*"Write your review to"*) rev=1 ;;
        *) rev= ;;
      esac
      if { [ "$FAKE_QUESTION" = inherited ] && [ -z "$rev" ]; } || { [ "$FAKE_QUESTION" = inherited_reviewer ] && [ -n "$rev" ]; }; then
        printf '%s\n' '- inherits: t1/Q-1' '  question: "inherited"' "  level: ${FAKE_LEVEL:-partial}" '  depends: "the notes model"' > "$pd_preg/questions.yaml"
      fi
    elif [ "$FAKE_QUESTION" = free ]; then
      printf '%s\n' '- id: Q-1' '  question: "Are snapshots saved?"' '  level: free' '  depends: "the notes model"' > "$pd_preg/questions.yaml"
    fi
  fi
fi
av_dec=$(printf '%s\n' "$2" | sed -n 's|.*`\(\.orquesta-research/[^`]*decision\.yaml\)`.*|\1|p' | head -1)
if [ -n "$av_dec" ]; then
  mkdir -p "$(dirname "$av_dec")"
  if [ -n "$FAKE_INVESTIGATE_NOTHING" ]; then
    printf 'id: Q-1\ndecision: ""\nwhy: "the regulation sets no average"\n' > "$av_dec"
  else
    printf 'id: Q-1\ndecision: "3.5"\nwhy: "scholarship regulation, art. 4"\n' > "$av_dec"
  fi
fi
pd_dec=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/questions/[^`]*/decision\.yaml\)`.*|\1|p' | head -1)
if [ -n "$pd_dec" ]; then
  mkdir -p "$(dirname "$pd_dec")"
  if [ -n "$FAKE_NO_WHY" ]; then
    printf 'id: %s\ndecision: %s\n' "${FAKE_DECISION_ID:-Q-1}" "${FAKE_DECISION:-chose A}" > "$pd_dec"
  else
    printf 'id: %s\ndecision: %s\nwhy: %s\n' "${FAKE_DECISION_ID:-Q-1}" "${FAKE_DECISION:-chose A}" "${FAKE_WHY:-just because}" > "$pd_dec"
  fi
fi
cm=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/commit/[^`]*\.yaml\)`.*|\1|p' | head -1)
if [ -n "$cm" ]; then
  mkdir -p "$(dirname "$cm")"
  if [ -n "$FAKE_BROKEN_COMMIT" ]; then
    printf '[\n' > "$cm"
  elif [ -n "$FAKE_COMMIT_MESSAGE" ]; then
    printf '.: "%s"\nrepos/x: "%s (anidado)"\n' "$FAKE_COMMIT_MESSAGE" "$FAKE_COMMIT_MESSAGE" > "$cm"
  fi
fi
cr=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/grow/[^`]*\.yaml\)`.*|\1|p' | head -1)
texto_cr="$FAKE_GROW"
if [ -n "$cr" ]; then
  paso_cr=$(basename "$cr" .yaml)
  nombre_var="FAKE_GROW_$(printf '%s' "$paso_cr" | tr '[:lower:]-' '[:upper:]_')"
  eval "valor_paso=\${$nombre_var}"
  [ -n "$valor_paso" ] && texto_cr="$valor_paso"
fi
if [ -n "$cr" ] && { [ -n "$texto_cr" ] || [ -n "$FAKE_BAD_GROW" ]; }; then
  if [ -z "$FAKE_GROW_STEP" ] || [ "$(basename "$cr" .yaml)" = "$FAKE_GROW_STEP" ]; then
    mkdir -p "$(dirname "$cr")"
    if [ -n "$FAKE_BAD_GROW" ]; then
      printf 'why: broken\nsteps: not-a-list\n' > "$cr"
    else
      marca="$(dirname "$(dirname "$cr")")/.grow-done-$(basename "$cr" .yaml)"
      if [ ! -f "$marca" ]; then
        printf '%s\n' "$texto_cr" > "$cr"
        touch "$marca"
      fi
    fi
  fi
fi
d='[]'
[ -n "$FAKE_REJECTION_IF" ] && printf '%s' "$2" | grep -q "$FAKE_REJECTION_IF" && FAKE_REJECTION=1
[ -n "$FAKE_REJECTION" ] && d='[{"tool_name":"Bash","tool_input":{"command":"git -C x branch -a"}}]'
[ -n "$FAKE_SHUTDOWN" ] && exit 1
limite="$FAKE_LIMIT"
[ -n "$FAKE_LIMIT_IF" ] && printf '%s' "$2" | grep -q "$FAKE_LIMIT_IF" && limite=1
# A limit cut arrives before the agent writes its note, which goes at the end.
nt=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/notes/[^`]*\.md\)`.*|\1|p' | head -1)
if [ -n "$nt" ] && [ -z "$limite" ] && { [ -z "$FAKE_NO_NOTE" ] || { [ "$FAKE_NO_NOTE" != terco ] && printf '%s' "$2" | grep -q 'You did not leave the handoff note'; }; }; then
  mkdir -p "$(dirname "$nt")"
  printf 'NOTE from %s: read docs, discarded Y.\n' "$(basename "$nt" .md)" > "$nt"
fi
nd=$(printf '%s\n' "$2" | sed -n 's|.*`\([^`]*/jobs/[^`]*/notes/[^`]*\.needs\.yaml\)`.*|\1|p' | head -1)
if [ -n "$nd" ] && [ -n "$FAKE_NEEDS" ]; then
  mkdir -p "$(dirname "$nd")"
  printf '%s\n' "$FAKE_NEEDS" > "$nd"
fi
case "$2" in
  *MANY_TOOLS*)
    i=0
    while [ $i -lt 5 ]; do
      printf '%s\n' '{"type":"assistant","session_id":"ses-author","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"ls"}}]}}'
      i=$((i+1))
    done
    sleep 4 ;;
  *ACTIVE_LONG*)
    i=0
    while [ $i -lt 4 ]; do
      printf '%s\n' '{"type":"step_start","sessionID":"ses-author","part":{}}'
      sleep 1
      i=$((i+1))
    done ;;
esac
if [ -n "$FAKE_WAIT_PAUSE" ]; then
  touch "$FAKE_WAIT_PAUSE/listo"
  i=0
  while [ ! -f "$FAKE_WAIT_PAUSE/seguir" ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done
  [ -f "$FAKE_WAIT_PAUSE/seguir" ] || exit 11
fi
if [ -n "$limite" ]; then
  echo "{\"type\":\"result\",\"is_error\":true,\"session_id\":\"$ses\",\"total_cost_usd\":0.5,\"duration_ms\":1000,\"result\":\"You have hit your session limit\",\"permission_denials\":[]}"
  exit 1
fi
echo "{\"type\":\"result\",\"session_id\":\"$ses\",\"total_cost_usd\":${FAKE_COST:-0.5},\"duration_ms\":2000,\"result\":\"$res\",\"permission_denials\":$d}"
"###;

// The research sources: `curl` leaves FAKE_SOURCE in its `-o` (it fails with FAKE_CURL_FAILS=1), and
// `markitdown` returns the file as is, as if it were already text.
pub const FAKE_CURL: &str = r#"#!/bin/sh
while [ $# -gt 0 ]; do [ "$1" = -o ] && o="$2"; shift; done
[ -n "$FAKE_CURL_FAILS" ] && { echo "curl: (6) Could not resolve host" >&2; exit 6; }
printf '%s' "${FAKE_SOURCE:-The operator gives PRIOR
 NOTICE to the cut-off.}" > "$o"
"#;

// A minimal OpenCode: it reads the prompt from standard input. With PROVIDER_ERROR it sends the
// OpenCode error event and stays alive, as the real one does; otherwise it answers and ends.
pub const FAKE_OPENCODE: &str = r#"#!/bin/sh
prompt=$(cat)
printf '%s\n' "opencode $*" >> "${FAKE_ROOT:-.}/llamadas.log"
case "$prompt" in
  *PROVIDER_ERROR*)
    printf '%s\n' '{"type":"error","sessionID":"ses-oc","error":{"name":"APIError","data":{"message":"OpenCode Go usage limit reached"}}}'
    sleep 30
    exit 1 ;;
esac
printf '%s\n' '{"type":"text","sessionID":"ses-oc","part":{"type":"text","text":"listo"}}'
"#;

pub const FAKE_MARKITDOWN: &str = "#!/bin/sh\ncat \"$1\"\n";
