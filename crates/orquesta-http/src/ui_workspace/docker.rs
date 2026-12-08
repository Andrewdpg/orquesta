//! Docker for the first-run screen: whether it is ready and how the base image build is going.

use orquesta_env::docker::{self, State};
use orquesta_presentation::view::{DockerBuild, DockerState, DockerStatus};

use super::Answer;

fn status() -> DockerStatus {
    let p = docker::progress();
    // While a build runs the answer is known without asking Docker again.
    let state = if p.running {
        DockerState::Building
    } else {
        match docker::state() {
            State::NotInstalled => DockerState::NotInstalled,
            State::NotRunning => DockerState::NotRunning,
            State::ImageMissing => DockerState::ImageMissing,
            State::Ready => DockerState::Ready,
        }
    };
    DockerStatus {
        state,
        build: DockerBuild {
            running: p.running,
            step: p.step,
            steps: p.steps,
            tail: p.tail,
            finished: p.finished,
        },
    }
}

/// `GET /api/docker`: reading starts nothing.
pub(super) fn read() -> Answer {
    Answer::json(status())
}

/// `POST /api/docker/build`: starts building the base image unless a build is already running. The
/// answer is the status after asking, so the page can show the build at once.
pub(super) fn build() -> Answer {
    docker::start_build();
    Answer::json(status())
}
