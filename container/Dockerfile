# Image where the orquesta agents run: they see the mounted project and nothing else from the host.
# Fixed versions: a harness that updates on its own changes results without anyone noticing.
FROM node:22-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends git ripgrep fd-find jq socat python3-pip \
    && rm -rf /var/lib/apt/lists/* && ln -s /usr/bin/fdfind /usr/local/bin/fd \
    && pip3 install --no-cache-dir --break-system-packages 'markitdown[docx,pdf]==0.1.3'
# codegraph: the agent queries the project index (`callers`, `impact`) instead of reading files.
RUN npm install -g @anthropic-ai/claude-code@2.1.300 opencode-ai@1.19.0 @colbymchenry/codegraph@0.9.4
# The real uid arrives with --user; HOME is a volume per project.
ENV HOME=/home/agente
RUN mkdir -p /home/agente && chmod 1777 /home/agente
