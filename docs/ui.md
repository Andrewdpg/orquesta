# The web UI

`orquesta ui` opens a browser UI over the same operations as the CLI. It comes in English and Spanish, light and dark, and works on a narrow screen. Anything you can do on the command line you can do here. For serving it read-only or remotely, see [server and API](server-and-api.md).

## First run

When Docker is missing or stopped, or the agents' base image is not built yet, the home page says so and can build the image while showing its progress. The Providers page shows which harnesses are connected and lets you connect, test or disconnect them.

## Home

The home page lists what is waiting for you across the projects of the open workspace: plans to approve, questions to answer, reviews to read, jobs that halted. Under it is the box where you start work. You write what you want, pick an intent (Build, Fix, Design, Investigate, or one of your own) and a project. "Advanced" adds the harness and model, the scope, a cost cap, a git worktree and links to other jobs.

There is also a side panel for quick questions about the project. One read-only agent answers; the question is not a job and nothing is saved.

## A project

The project page lists its jobs by module, with their stage and what each one waits for. From there you can start a journey, create a worktree, edit the project's extra context, deal with symlinks that leave the project, and open the settings:

- Preparation holds the Dockerfile, services and baselines. It shows the build output when the Dockerfile fails, can have an agent propose them, and lists files that arrived with a clone and are not accepted yet.
- Models sets the model policy.
- Templates lists the built-in intents and journeys and your own. Yours are edited on a canvas of steps or as YAML, with the server's validation shown beside it.

## A job

The header shows the stage, the cost and the decision the job is waiting for. The tabs:

| Tab | Shows |
|---|---|
| Flow | The plan as a graph, with the harness and model of each step. Editable before approval; steps can be added afterwards. A step opens its prompt, files and questions. |
| Activity | The runs in order, with the tool calls and commands of each agent, and the steps still queued. |
| Changes | The files changed, with a diff for each, grouped by step or by folder. |
| Files | What the agents produced: reviews, research findings, answers. |
| Questions | Open questions, with answer, assume, delegate and research. |
| Details | Scope, checks and their results, accepted known failures, review rounds, approvals and rejections. |

A finished job offers "What next?", with the intents that usually follow. A journey is shown as a strip with the state of each job.

The research map of an Investigate job has its own editor. Before you approve it you can add, merge, split, rename or remove areas and give an area its own agent. Each area shows where it came from and the questions it carries.

## Releases

If the workspace declares releases, the Releases page shows each with its projects and the gates that have to be marked done before it ships.
