# Notifications V2 - Deployment Guide

**Author**: Extracted from design documentation  
**Last Updated**: March 24, 2026  
**Target Audience**: DevOps engineers and deployment maintainers

---

## Table of Contents

1. [Introduction](#1-introduction)
2. [Platform & Orchestration](#2-platform--orchestration)
3. [Deployment Model](#3-deployment-model)
4. [Kubernetes Configuration](#4-kubernetes-configuration)

---

## 1. Introduction

Notifications V2 is deployed as two independent Kubernetes CronJobs:

- **Scheduler**: Runs periodically (hourly) to schedule notifications for users
- **Runner**: Runs frequently (every 10 minutes) to deliver pending notifications

This two-binary architecture provides:
- Independent failure domains (Scheduler crash doesn't block delivery)
- Different execution profiles (hourly vs every 10 minutes)
- Simplified operational reasoning (single responsibility per component)

**Related Documentation**:
- For system architecture and algorithms, see `DESIGN.md`
- For code architecture and implementation patterns, see `TECH.md`

---

## 2. Platform & Orchestration

### 2.1 Technology Overview

| Component | Technology | Purpose |
|-----------|-----------|---------|
| Container | Docker | Standard containerization for reproducible deployments |
| Orchestration | Kubernetes | CronJob primitive maps naturally to scheduled tasks. Self-healing restarts. Easy horizontal scaling. |

### 2.2 Why Two Separate Binaries?

**Different Execution Frequencies**:
- Scheduler: Hourly (low frequency, can afford to be slower)
- Runner: Every 10 minutes (high frequency, must be fast)

**Different Computational Profiles**:
- Scheduler: Complex aggregation queries, randomization algorithms
- Runner: Simple atomic claims, straightforward delivery

**Independent Failure Domains**:
- Scheduler failure doesn't block notification delivery
- Runner failure doesn't prevent new scheduling

**Simplified Operational Reasoning**:
- Each component has single responsibility
- Easier to debug, monitor, and scale independently

---

## 3. Deployment Model

### 3.1 Platform

**Platform**: Kubernetes CronJobs

### 3.2 Scheduler Execution

- **Frequency**: Hourly (configurable)
- **Concurrency**: Single job per execution
- **Restart Policy**: OnFailure

### 3.3 Runner Execution

- **Frequency**: Every 10 minutes
- **Concurrency**: Multiple pods supported (atomic leasing prevents conflicts)
- **Restart Policy**: OnFailure

---

## 4. Kubernetes Configuration

### 4.1 Scheduler CronJob

**Complete Kubernetes manifest**:

```yaml
apiVersion: batch/v1
kind: CronJob
metadata:
  name: notifications-scheduler
  namespace: soma-production
  labels:
    app: notifications-v2
    component: scheduler
spec:
  schedule: "0 * * * *"  # Every hour at :00
  concurrencyPolicy: Forbid  # Don't run multiple simultaneously
  successfulJobsHistoryLimit: 3
  failedJobsHistoryLimit: 3
  jobTemplate:
    spec:
      backoffLimit: 2  # Retry failed jobs twice
      template:
        metadata:
          labels:
            app: notifications-v2
            component: scheduler
        spec:
          containers:
          - name: scheduler
            image: notifications_v2:latest
            command: ["/app/scheduler"]
            env:
            - name: MONGODB_URI
              valueFrom:
                secretKeyRef:
                  name: mongo-credentials
                  key: uri
            - name: MONGODB_DATABASE
              value: "soma_production"
            - name: STUDY_NAME
              value: "soma_main_study"
            - name: DAILY_NOTIFICATION_COUNT
              value: "3"
            resources:
              requests:
                memory: "256Mi"
                cpu: "100m"
              limits:
                memory: "512Mi"
                cpu: "500m"
          restartPolicy: OnFailure
```

---

### 4.2 Runner CronJob

**Complete Kubernetes manifest**:

```yaml
apiVersion: batch/v1
kind: CronJob
metadata:
  name: notifications-runner
  namespace: soma-production
  labels:
    app: notifications-v2
    component: runner
spec:
  schedule: "*/10 * * * *"  # Every 10 minutes
  concurrencyPolicy: Allow  # Multiple runners OK (atomic leasing)
  successfulJobsHistoryLimit: 3
  failedJobsHistoryLimit: 3
  jobTemplate:
    spec:
      backoffLimit: 2
      template:
        metadata:
          labels:
            app: notifications-v2
            component: runner
        spec:
          containers:
          - name: runner
            image: notifications_v2:latest
            command: ["/app/runner"]
            env:
            - name: MONGODB_URI
              valueFrom:
                secretKeyRef:
                  name: mongo-credentials
                  key: uri
            - name: MONGODB_DATABASE
              value: "soma_production"
            - name: EXPO_ACCESS_TOKEN
              valueFrom:
                secretKeyRef:
                  name: expo-credentials
                  key: access_token
            resources:
              requests:
                memory: "128Mi"
                cpu: "50m"
              limits:
                memory: "256Mi"
                cpu: "200m"
          restartPolicy: OnFailure
```

---

### 4.3 Key Configuration Choices

| Setting | Component | Value | Rationale |
|---------|-----------|-------|-----------|
| **schedule** | Scheduler | `"0 * * * *"` | Every hour at :00 minutes. Ensures users get fresh notifications for the next day. |
| **schedule** | Runner | `"*/10 * * * *"` | Every 10 minutes. Balances timely delivery with system load. |
| **concurrencyPolicy** | Scheduler | `Forbid` | Prevent overlapping runs to avoid duplicate scheduling (idempotency is "ish", not perfect). |
| **concurrencyPolicy** | Runner | `Allow` | Multiple pods are safe due to atomic leasing mechanism. Enables horizontal scaling. |
| **restartPolicy** | Both | `OnFailure` | Kubernetes retries failed jobs automatically. Idempotent operations make retries safe. |
| **backoffLimit** | Both | `2` | Retry twice before marking job as failed. Handles transient errors (network timeouts, temporary DB issues). |
| **successfulJobsHistoryLimit** | Both | `3` | Keep last 3 successful runs for debugging and auditing. |
| **failedJobsHistoryLimit** | Both | `3` | Keep last 3 failed runs for troubleshooting. |

---

### 4.4 Resource Limits Explained

**Scheduler Resources**:
- **Requests**: `256Mi` memory, `100m` CPU
- **Limits**: `512Mi` memory, `500m` CPU
- **Rationale**: Scheduler runs complex MongoDB aggregation queries and processes all users in a single run. Higher memory for query results, higher CPU for randomization algorithms.

**Runner Resources**:
- **Requests**: `128Mi` memory, `50m` CPU
- **Limits**: `256Mi` memory, `200m` CPU
- **Rationale**: Runner processes notifications one at a time with simple atomic claims. Lower resource requirements per pod. Can scale horizontally if needed.

---

### 4.5 Secrets Management

**Required Kubernetes Secrets**:

```yaml
# MongoDB credentials
apiVersion: v1
kind: Secret
metadata:
  name: mongo-credentials
  namespace: soma-production
type: Opaque
data:
  uri: <base64-encoded-mongodb-uri>

# Expo push notification credentials
apiVersion: v1
kind: Secret
metadata:
  name: expo-credentials
  namespace: soma-production
type: Opaque
data:
  access_token: <base64-encoded-expo-token>
```

**Creating secrets**:

```bash
# MongoDB URI secret
kubectl create secret generic mongo-credentials \
  --from-literal=uri='mongodb://user:password@host:27017/database' \
  -n soma-production

# Expo access token secret
kubectl create secret generic expo-credentials \
  --from-literal=access_token='your-expo-access-token-here' \
  -n soma-production
```

---

### 4.6 Deployment Commands

**Deploy Scheduler**:
```bash
kubectl apply -f k8s/scheduler-cronjob.yaml
```

**Deploy Runner**:
```bash
kubectl apply -f k8s/runner-cronjob.yaml
```

**Verify Deployment**:
```bash
# Check CronJob status
kubectl get cronjobs -n soma-production

# Check recent job executions
kubectl get jobs -n soma-production --sort-by=.metadata.creationTimestamp

# Check pod logs
kubectl logs -n soma-production -l component=scheduler --tail=100
kubectl logs -n soma-production -l component=runner --tail=100
```

**Manual Trigger** (for testing):
```bash
# Manually trigger scheduler
kubectl create job --from=cronjob/notifications-scheduler manual-scheduler-run -n soma-production

# Manually trigger runner
kubectl create job --from=cronjob/notifications-runner manual-runner-run -n soma-production
```

---

## 5. Environment Variables

While environment variables are defined in the Kubernetes manifests above, here's a reference for all configuration:

**Scheduler Configuration**:

| Variable | Required | Example | Description |
|----------|----------|---------|-------------|
| `MONGODB_URI` | Yes | `mongodb://localhost:27017` | MongoDB connection string |
| `MONGODB_DATABASE` | Yes | `soma_production` | Database name |
| `STUDY_NAME` | Yes | `soma_main_study` | Study identifier for filtering users |
| `DAILY_NOTIFICATION_COUNT` | Yes | `3` | Number of notifications per user per day |

**Runner Configuration**:

| Variable | Required | Example | Description |
|----------|----------|---------|-------------|
| `MONGODB_URI` | Yes | `mongodb://localhost:27017` | MongoDB connection string |
| `MONGODB_DATABASE` | Yes | `soma_production` | Database name |
| `EXPO_ACCESS_TOKEN` | Yes | `<token>` | Expo Push Service authentication token |

**Note**: In production, `MONGODB_URI` and `EXPO_ACCESS_TOKEN` should always come from Kubernetes Secrets (as shown in the manifests above), never from plain environment variables.

---

## 6. Container Image Build

**Dockerfile** (should exist in project root):

```dockerfile
FROM rust:1.75 as builder
WORKDIR /app
COPY . .
RUN cargo build --release --bins

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/scheduler /app/scheduler
COPY --from=builder /app/target/release/runner /app/runner
```

**Build and Push**:

```bash
# Build image
docker build -t notifications_v2:latest .

# Tag for registry
docker tag notifications_v2:latest your-registry.com/notifications_v2:latest

# Push to registry
docker push your-registry.com/notifications_v2:latest
```

**Update Kubernetes manifests** to use the registry image:
```yaml
containers:
- name: scheduler
  image: your-registry.com/notifications_v2:latest
```

---

## 7. Troubleshooting

### 7.1 Scheduler Not Running

**Symptoms**: No new notifications being created

**Check**:
```bash
# Check CronJob status
kubectl get cronjob notifications-scheduler -n soma-production

# Check recent job runs
kubectl get jobs -n soma-production | grep scheduler

# Check pod logs
kubectl logs -n soma-production -l component=scheduler --tail=100
```

**Common Issues**:
- CronJob suspended: `kubectl patch cronjob notifications-scheduler -n soma-production -p '{"spec":{"suspend":false}}'`
- MongoDB connection failure: Verify `mongo-credentials` secret
- Study not found: Verify `STUDY_NAME` matches database

### 7.2 Runner Not Delivering Notifications

**Symptoms**: Notifications stuck in "pending" status

**Check**:
```bash
# Check CronJob status
kubectl get cronjob notifications-runner -n soma-production

# Check recent job runs
kubectl get jobs -n soma-production | grep runner

# Check pod logs
kubectl logs -n soma-production -l component=runner --tail=100
```

**Common Issues**:
- Expo token invalid: Verify `expo-credentials` secret
- MongoDB connection failure: Verify `mongo-credentials` secret
- All notifications in future: Check system clock sync

### 7.3 Pods Crashing

**Check resource limits**:
```bash
# Describe pod to see OOMKilled or resource issues
kubectl describe pod <pod-name> -n soma-production

# Check resource usage
kubectl top pod -n soma-production -l app=notifications-v2
```

**Solutions**:
- OOMKilled: Increase memory limits in CronJob spec
- CPU throttling: Increase CPU limits
- Persistent crashes: Check application logs for errors

---

## 8. Rollback Procedure

If a deployment introduces issues:

```bash
# List previous revisions
kubectl rollout history cronjob/notifications-scheduler -n soma-production

# Rollback to previous version
# Note: For CronJobs, you need to update the image manually
kubectl set image cronjob/notifications-scheduler \
  scheduler=your-registry.com/notifications_v2:previous-tag \
  -n soma-production

kubectl set image cronjob/notifications-runner \
  runner=your-registry.com/notifications_v2:previous-tag \
  -n soma-production
```

---

## Conclusion

This deployment guide covers the essential configuration for running Notifications V2 in a Kubernetes environment. The two-binary CronJob architecture provides a simple, maintainable deployment model that scales naturally with Kubernetes.

**For more information**:
- System design and algorithms: See `DESIGN.md`
- Code architecture and patterns: See `TECH.md`

**Questions?** Contact the development team or refer to the main documentation files.
