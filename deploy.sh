#!/usr/bin/env bash
set -Eeuo pipefail

# Expected on the VPS:
#   /home/debian/orderbook-service/.env
#
# The container listens on CONTAINER_PORT (3000) and is published on
# HOST_PORT (3001), so it does not collide with services using host port 3000.
#
# Usage:
#   IMAGE_TAG=<git-sha> ./deploy.sh

CONTAINER="${CONTAINER:-orderbook-service}"
IMAGE_REPO="${IMAGE_REPO:-ghcr.io/facutk/rust-orderbook}"
IMAGE_TAG="${IMAGE_TAG:?IMAGE_TAG must be supplied}"
NEW_IMAGE="${IMAGE_REPO}:${IMAGE_TAG}"
ENV_FILE="${ENV_FILE:-/home/debian/orderbook-service/.env}"
HOST_PORT="${HOST_PORT:-3001}"
CONTAINER_PORT="${CONTAINER_PORT:-3000}"
HEALTH_URL="${HEALTH_URL:-http://127.0.0.1:${HOST_PORT}/status}"

if [[ ! -f "$ENV_FILE" ]]; then
    echo "Environment file not found: $ENV_FILE" >&2
    exit 1
fi

OLD_IMAGE="$(docker inspect "$CONTAINER" --format '{{.Image}}' 2>/dev/null || true)"

echo "Pulling image $NEW_IMAGE..."
runuser -u debian -- docker pull "$NEW_IMAGE"

rollback() {
    echo "Deployment failed. Rolling back..." >&2
    docker rm -f "$CONTAINER" >/dev/null 2>&1 || true

    if [[ -z "$OLD_IMAGE" ]]; then
        echo "No previous image to roll back to." >&2
        return
    fi

    if docker run -d \
        --name "$CONTAINER" \
        --restart unless-stopped \
        -p "${HOST_PORT}:${CONTAINER_PORT}" \
        -e "BIND_ADDR=0.0.0.0:${CONTAINER_PORT}" \
        --env-file "$ENV_FILE" \
        "$OLD_IMAGE" >/dev/null; then
        echo "Rollback container started." >&2
    else
        echo "Rollback container failed to start." >&2
    fi
}

echo "Deploying $NEW_IMAGE..."

docker rm -f "$CONTAINER" >/dev/null 2>&1 || true

if ! docker run -d \
    --name "$CONTAINER" \
    --restart unless-stopped \
    -p "${HOST_PORT}:${CONTAINER_PORT}" \
    -e "BIND_ADDR=0.0.0.0:${CONTAINER_PORT}" \
    --env-file "$ENV_FILE" \
    "$NEW_IMAGE" >/dev/null; then
    rollback
    exit 1
fi

echo "Waiting for application health at $HEALTH_URL..."

for _ in $(seq 1 30); do
    if curl -fsS --max-time 2 "$HEALTH_URL" >/dev/null; then
        echo "Deployment successful."
        curl -fsS --max-time 2 "$HEALTH_URL"
        echo
        exit 0
    fi
    sleep 2
done

echo "Health check failed for $NEW_IMAGE" >&2
docker logs --tail 50 "$CONTAINER" >&2 || true

rollback
exit 1
