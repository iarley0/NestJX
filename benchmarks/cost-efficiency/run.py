#!/usr/bin/env python3
"""Linux/Docker cgroup benchmark. Load generation and PostgreSQL run outside the app cgroup."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import atexit
import hashlib
import json
import os
import platform
import re
import shutil
import socket
import statistics
import subprocess
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESULTS = ROOT / "benchmarks/results"
ADAPTERS = ("nestjs-express", "nestjs-fastify", "nestjs-node", "nestjx", "nestjx-native")
DEFAULT_ADAPTERS = tuple(a for a in ADAPTERS if a != "nestjx-native")
NATIVE_SUPPORTED_SCENARIOS = ("json", "validate", "compression", "edge-offload")
NATIVE_BENCH_BINARY = "target/release/nestjx-bench-native"
PROFILES = ((0.5, 128), (0.5, 256), (1, 256), (1, 512), (2, 512), (2, 1024))
SCENARIOS = ("small", "medium", "validate", "jwt", "postgres", "authenticated-postgres", "mixed")
SPECS = {
    "json": ("GET", "/json", None, None),
    "edge-offload": ("GET", "/catalog", None, "benchmark"),
    "small": ("GET", "/small", None, None),
    "medium": ("GET", "/medium", None, None),
    "validate": ("POST", "/validate", '{"name":"widget","quantity":3}', None),
    "jwt": ("GET", "/jwt", None, "benchmark"),
    "postgres": ("GET", "/postgres", None, None),
    "authenticated-postgres": ("GET", "/authenticated-postgres", None, "benchmark"),
    "mixed": ("GET", "/mixed", None, "benchmark"),
    "compression": ("GET", "/compression", None, None),
}
PG_NAME = f"nestjx-cost-benchmark-postgres-{os.getpid()}"
PG_STARTED = False
PG_VERSION = None


def cleanup_postgres():
    if PG_STARTED:
        subprocess.run(["docker", "rm", "-f", PG_NAME], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL)


def run(command, **kwargs):
    return subprocess.run(command, check=True, text=True, **kwargs)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def package_version(name):
    package = ROOT / "node_modules" / name / "package.json"
    return json.loads(package.read_text())["version"]


def http(url, method="GET", body=None, headers=None, timeout=3):
    request = urllib.request.Request(url, data=body, headers=headers or {}, method=method)
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.status, dict(response.headers), response.read()


def ensure_postgres():
    global PG_STARTED, PG_VERSION
    run(["docker", "run", "-d", "--name", PG_NAME, "--rm", "-p", "127.0.0.1::5432",
         "-e", "POSTGRES_PASSWORD=benchmark", "-e", "POSTGRES_DB=benchmark", "postgres:16-alpine"],
        stdout=subprocess.DEVNULL)
    PG_STARTED = True
    port = run(["docker", "inspect", "-f",
                '{{(index (index .NetworkSettings.Ports "5432/tcp") 0).HostPort}}', PG_NAME],
               capture_output=True).stdout.strip()
    url = f"postgresql://postgres:benchmark@127.0.0.1:{port}/benchmark"
    for _ in range(60):
        if subprocess.run(["docker", "exec", PG_NAME, "pg_isready", "-U", "postgres"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
            setup = subprocess.run(
                ["docker", "exec", PG_NAME, "psql", "-U", "postgres", "-d", "benchmark", "-c",
                 "CREATE TABLE IF NOT EXISTS benchmark_items (id integer primary key, label text not null);"
                 "INSERT INTO benchmark_items VALUES (1, 'fixture') ON CONFLICT (id) DO UPDATE SET label=EXCLUDED.label;"],
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            if setup.returncode == 0:
                PG_VERSION = subprocess.run(
                    ["docker", "exec", PG_NAME, "psql", "-U", "postgres", "-d", "benchmark",
                     "-Atc", "SHOW server_version"],
                    capture_output=True, text=True, check=True).stdout.strip()
                return url
        time.sleep(1)
    raise RuntimeError("PostgreSQL container did not become ready")


def build_container_command(adapter, container_name, cpu, memory, env, node_image):
    base = ["docker", "run", "-d", "--name", container_name, "--network", "host",
            "--cpus", str(cpu), "--memory", f"{memory}m", "--memory-swap", f"{memory}m",
            "-v", f"{ROOT}:/workspace:ro", "-w", "/workspace", *env]
    if adapter == "nestjx-native":
        return [*base, "--entrypoint", f"/workspace/{NATIVE_BENCH_BINARY}", node_image]
    return [*base, node_image, "node", "benchmarks/dist/cost-efficiency/server.mjs", adapter]


def preflight_native_binary(node_image, binary_rel=NATIVE_BENCH_BINARY):
    result = subprocess.run(
        ["docker", "run", "--rm", "-v", f"{ROOT}:/workspace:ro",
         "--entrypoint", "ldd", node_image, f"/workspace/{binary_rel}"],
        capture_output=True, text=True,
    )
    combined = (result.stdout or "") + "\n" + (result.stderr or "")
    if "statically linked" in combined.lower() or "not a dynamic executable" in combined.lower():
        return
    if result.returncode != 0 or "not found" in combined.lower():
        raise RuntimeError(
            f"native binary {binary_rel} failed ldd preflight inside {node_image}:\n"
            f"{combined.strip()}\n"
            "Host glibc symbols may exceed the container's glibc. Build inside a matching container "
            "(e.g., `rust:1-bookworm` or static musl via `rust:alpine`) and rerun with --skip-build."
        )


def event_loop_metrics_valid(adapter, event_loop):
    if not isinstance(event_loop, dict) or "unavailable" in event_loop:
        return False
    if adapter == "nestjx-native":
        return event_loop.get("runtime") == "native-rust"
    return (
        event_loop.get("eventLoopP50Ms") is not None
        and event_loop.get("eventLoopP99Ms") is not None
    )


def validate_adapter_scenarios(adapters, scenarios):
    if "nestjx-native" not in adapters:
        return
    unsupported = [s for s in scenarios if s not in NATIVE_SUPPORTED_SCENARIOS]
    if unsupported:
        supported_list = ", ".join(NATIVE_SUPPORTED_SCENARIOS)
        unsupported_list = ", ".join(unsupported)
        raise ValueError(
            f"adapter 'nestjx-native' does not support scenario(s): {unsupported_list}. "
            f"Supported native scenarios: {supported_list}"
        )


def scenario_variants(scenario, compression_levels, encodings=None):
    if scenario not in ("compression", "edge-offload"):
        return [(None, None)]
    if encodings is None:
        variants = [] if scenario == "edge-offload" else [(None, None)]
        variants.extend((enc, level) for enc in ("gzip", "br") for level in compression_levels)
        return variants
    variants = []
    for enc in encodings:
        if enc == "identity":
            if scenario == "edge-offload":
                raise ValueError("edge-offload requires compressed encodings (gzip or br)")
            variants.append((None, None))
        else:
            variants.extend((enc, level) for level in compression_levels)
    return variants


def measure(adapter, profile, scenario, rate, args, repetition, compression=None):
    cpu, memory = profile
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    method, path, body, auth = SPECS[scenario]
    headers = {}
    if body:
        headers["content-type"] = "application/json"
    if auth:
        headers["authorization"] = "Bearer " + JWT
    if compression:
        headers["accept-encoding"] = compression
    target = f"http://127.0.0.1:{port}{path}"
    container_name = f"nestjx-bench-{os.getpid()}"
    env = ["-e", "NODE_ENV=production", "-e", f"BENCH_PORT={port}",
           "-e", f"BENCH_COMPRESSION={'1' if compression else '0'}",
           "-e", f"BENCH_COMPRESSION_LEVEL={args.compression_level}"]
    if args.database_url:
        env += ["-e", f"DATABASE_URL={args.database_url}"]
    if scenario == "edge-offload":
        env += ["-e", "BENCH_EDGE=1"]
    if args.cpuset_cpus:
        env += ["--cpuset-cpus", args.cpuset_cpus]
    command = build_container_command(adapter, container_name, cpu, memory, env, args.node_image)
    try:
        run(command, capture_output=True)
        for _ in range(60):
            try:
                response_status, _, response_body = http(
                    target, method, body.encode() if body else None, headers)
                expected_status = 201 if method == "POST" else 200
                if response_status != expected_status:
                    raise AssertionError(f"preflight returned HTTP {response_status}; expected {expected_status}")
                if not compression:
                    verify_business_response(scenario, json.loads(response_body))
                break
            except urllib.error.HTTPError as error:
                raise RuntimeError(f"preflight returned HTTP {error.code}") from error
            except AssertionError:
                raise
            except Exception:
                inspect = subprocess.run(["docker", "inspect", "-f", "{{.State.Running}}", container_name],
                                         capture_output=True, text=True)
                if inspect.returncode or inspect.stdout.strip() != "true":
                    logs = subprocess.run(["docker", "logs", container_name], capture_output=True, text=True)
                    raise RuntimeError("application exited before readiness: " +
                                       (logs.stdout + logs.stderr)[-2000:])
                time.sleep(.25)
        else:
            raise RuntimeError("application readiness timed out")
        compression_evidence = None
        edge = scenario == "edge-offload"
        if edge:
            compression_evidence = verify_edge(adapter, target, headers, compression, args.compression_level)
        elif scenario == "compression":
            compression_evidence = verify_compression(target, compression, args.compression_level)

        def generate(duration, rps):
            if edge:
                return edge_load(target, headers, duration, rps, args)
            return oha(target, method, body, headers, duration, rps, args)

        if args.warmup:
            generate(args.warmup, max(5 if edge else 1, int(rate * .7)))
        time.sleep(.5)
        before = cgroup_metrics(container_name)
        idle = before
        reset_status, _, _ = http(target.rsplit("/", 1)[0] + "/benchmark-metrics/reset", "POST")
        if reset_status != 201:
            raise RuntimeError(f"event-loop histogram reset returned HTTP {reset_status}")
        start = time.monotonic()
        load = generate(args.duration, rate)
        elapsed = time.monotonic() - start
        event_loop = safe_get(target.rsplit("/", 1)[0] + "/benchmark-metrics")
        after = cgroup_metrics(container_name)
        state = container_state(container_name)
        if state.get("OOMKilled"):
            raise RuntimeError("application container was OOM-killed during the measurement")
        if state.get("Running") is not True:
            raise RuntimeError(f"application container exited during the measurement: {state.get('ExitCode')}")
        required_cgroup = ("cpu.stat", "memory.current", "memory.peak", "memory.events",
                           "cpu.max", "memory.max")
        if any(name not in before or name not in after for name in required_cgroup):
            raise RuntimeError("required cgroup metrics were unavailable")
        expected_quota = f"{int(cpu * 100000)} 100000"
        expected_memory = memory * 1024 * 1024
        limits_applied = before["cpu.max"] == expected_quota and before["memory.max"] == expected_memory
        if not limits_applied:
            raise RuntimeError(f"cgroup limits mismatch: cpu.max={before['cpu.max']}, memory.max={before['memory.max']}")
        logs = subprocess.run(["docker", "logs", container_name], capture_output=True, text=True).stderr
        events = after.get("memory.events", {})
        oom = state.get("OOMKilled", False) or events.get("oom_kill", 0) > before.get("memory.events", {}).get("oom_kill", 0)
        proc = proc_usage(container_name)
        cpu_delta = counter_delta(before.get("cpu.stat", {}), after.get("cpu.stat", {}))
        user_seconds = cpu_delta.get("user_usec", 0) / 1_000_000
        system_seconds = cpu_delta.get("system_usec", 0) / 1_000_000
        cpu_seconds = user_seconds + system_seconds
        total = sum(load.get("statusCodeDistribution", {}).values()) + sum(load.get("errorDistribution", {}).values())
        expected_status = 201 if method == "POST" else 200
        expected = load.get("statusCodeDistribution", {}).get(str(expected_status), 0)
        measured_duration = args.duration
        actual_offered_rps = total / measured_duration
        offered_rate_attained = actual_offered_rps >= rate * .99
        timeouts = sum(count for error, count in load.get("errorDistribution", {}).items()
                       if "timeout" in error.lower() or "deadline" in error.lower() or "abort" in error.lower())
        unexpected = total - expected
        latency = load.get("latencyPercentiles", {})
        p95, p99 = latency.get("p95", 0) * 1000, latency.get("p99", 0) * 1000
        error_rate = unexpected / max(total, 1)
        metrics_complete = (
            all(key in cpu_delta for key in ("usage_usec", "user_usec", "system_usec"))
            and limits_applied
            and "memory.current" in after and "memory.peak" in after
            and proc.get("rssBytes") is not None
            and event_loop_metrics_valid(adapter, event_loop)
        )
        if edge:
            hits = event_loop.get("cacheHits")
            public_ok = load["public"]["statusCodeDistribution"].get("200", 0)
            metrics_complete &= hits is not None and hits >= public_ok and public_ok > 0
            for key, share in (("public", .2), ("private", .8)):
                stream = load[key]
                attempts = sum(stream["statusCodeDistribution"].values()) + sum(stream["errorDistribution"].values())
                offered_rate_attained &= attempts >= rate * share * measured_duration * .99
        passed = slo_passed(
            metrics_complete, offered_rate_attained, oom, p95, p99,
            unexpected, timeouts, error_rate, args,
        )
        return {
            "adapter": adapter, "profile": {"vCPU": cpu, "memoryMiB": memory}, "scenario": scenario,
            "compression": compression, "compressionLevel": args.compression_level if compression else None,
            "offeredRps": rate, "actualOfferedRps": actual_offered_rps,
            "offeredRateAttained": offered_rate_attained,
            "successfulRps": expected / measured_duration,
            "benchmarkWindowSeconds": measured_duration,
            "expectedStatusCode": expected_status,
            "requests": total, "successfulRequests": expected, "unexpectedErrors": unexpected,
            "statusCodeDistribution": load.get("statusCodeDistribution", {}),
            "errorDistribution": load.get("errorDistribution", {}),
            "timeouts": timeouts, "errorRate": error_rate,
            "p50Ms": latency.get("p50", 0) * 1000, "p95Ms": p95, "p99Ms": p99,
            "cpuUserSeconds": user_seconds, "cpuSystemSeconds": system_seconds,
            "cpuSecondsPerMillion": ((cpu_seconds / max(expected, 1)) * 1_000_000),
            "cpuThrottling": counter_delta(before.get("cpu.stat", {}), after.get("cpu.stat", {})),
            "resourceLimits": {"cpu.max": after["cpu.max"], "memory.max": after["memory.max"],
                               "verified": limits_applied},
            "rssBytes": proc.get("rssBytes"),
            "pssBytes": proc.get("pssBytes"), "memoryCurrentBytes": after.get("memory.current"),
            "memoryPeakBytes": after.get("memory.peak"), "idleMemoryBytes": idle.get("memory.current"),
            "oom": oom, "memoryEvents": events, "passedSlo": passed,
            "measurementsComplete": metrics_complete, "eventLoop": event_loop,
            "networkBytesPerResponse": wire_bytes(target, headers),
            "networkMeasurementScope": "HTTP response body bytes; excludes headers and transport overhead",
            "compressionEvidence": compression_evidence,
            "loadGenerator": args.oha_version, "repetition": repetition, "elapsedSeconds": elapsed,
            "containerLogsTail": logs[-1000:] if oom else None,
            "rawLoad": load,
            **({"cacheHitFraction": hits / total if hits is not None and total else None} if edge else {}),
        }
    except Exception as error:
        state = container_state(container_name)
        oom = state.get("OOMKilled", False)
        cgroup = cgroup_metrics(container_name)
        return {"adapter": adapter, "profile": {"vCPU": cpu, "memoryMiB": memory},
                "scenario": scenario, "compression": compression,
                "compressionLevel": args.compression_level if compression else None,
                "offeredRps": rate, "oom": oom, "failure": str(error),
                "memoryEvents": cgroup.get("memory.events"),
                "passedSlo": False,
                "repetition": repetition}
    finally:
        subprocess.run(["docker", "rm", "-f", container_name], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL)


JWT = ""


def safe_get(url):
    try:
        return json.loads(http(url)[2])
    except Exception as error:
        return {"unavailable": str(error)}


def header_value(headers, name):
    return next((value for key, value in headers.items() if key.lower() == name.lower()), None)


def wire_bytes(url, headers):
    try:
        _, response_headers, body = http(url, headers=headers)
        length = next((v for k, v in response_headers.items() if k.lower() == "content-length"), None)
        return int(length) if length else len(body)
    except Exception:
        return 0


def verify_business_response(scenario, body):
    if scenario == "json":
        assert body == {"message": "hello"}
    elif scenario == "small":
        assert body == {"ok": True, "id": 1}
    elif scenario == "medium":
        assert len(body["items"]) == 32
    elif scenario == "validate":
        assert body == {"name": "widget", "quantity": 3}
    elif scenario == "jwt":
        assert body == {"authenticated": True}
    elif scenario in ("postgres", "authenticated-postgres"):
        assert body == {"id": 1, "label": "fixture"}
    elif scenario == "mixed":
        assert body["record"] == {"id": 1, "label": "fixture"} and len(body["items"]) == 16
    elif scenario == "compression":
        assert len(body["items"]) == 128


def counter_delta(before, after):
    return {key: max(0, value - before.get(key, 0)) for key, value in after.items()}


def ramp(adapter, profile, scenario, args, slo, encoding, level):
    samples = []
    for rate in args.rates:
        repeats = [measure(adapter, profile, scenario, rate, args, rep, encoding)
                   for rep in range(1, args.repetitions + 1)]
        samples.extend(repeats)
        passed = sum(row["passedSlo"] for row in repeats)
        print(f"{adapter} {scenario} {encoding} {rate} rps: {passed}/{args.repetitions} passed", flush=True)
        if passed != args.repetitions:
            break
    samples.append(capacity_summary(adapter, profile, scenario, samples, args.repetitions,
                                    slo, encoding, level))
    return samples


def slo_passed(metrics_complete, offered_rate_attained, oom, p95, p99,
               unexpected, timeouts, error_rate, args):
    return (
        metrics_complete
        and offered_rate_attained
        and not oom
        and p95 <= args.slo_p95
        and p99 <= args.slo_p99
        and unexpected == 0
        and timeouts == 0
        and error_rate <= args.max_error_rate
    )


def capacity_summary(adapter, profile, scenario, samples, repetitions, slo,
                     compression=None, compression_level=None):
    tested_rates = sorted({row["offeredRps"] for row in samples})
    passing_rates = [
        rate for rate in tested_rates
        if len(repeats := [row for row in samples if row["offeredRps"] == rate]) == repetitions
        and all(row.get("passedSlo") for row in repeats)
    ]
    sustainable = max(passing_rates, default=0)
    return {
        "adapter": adapter, "profile": {"vCPU": profile[0], "memoryMiB": profile[1]},
        "scenario": scenario, "compression": compression, "compressionLevel": compression_level,
        "maximumSustainableOfferedRps": sustainable,
        "maximumSustainableSuccessfulRps": (
            statistics.median(row["successfulRps"] for row in samples
                              if row["offeredRps"] == sustainable) if sustainable else 0),
        "capacitySearchCensored": bool(sustainable and sustainable == max(tested_rates)),
        "slo": slo, "method": "highest tested passing constant-arrival rate",
    }


def cgroup_metrics(container):
    result = {}
    for name in ("cpu.stat", "memory.current", "memory.peak", "memory.events", "cpu.max", "memory.max"):
        output = subprocess.run(["docker", "exec", container, "cat", f"/sys/fs/cgroup/{name}"],
                                capture_output=True, text=True)
        if output.returncode == 0:
            if name in ("cpu.stat", "memory.events"):
                result[name] = {k: int(v) for k, v in (line.split() for line in output.stdout.splitlines())}
            elif name == "cpu.max":
                result[name] = output.stdout.strip()
            else:
                value = output.stdout.strip()
                result[name] = int(value) if value.isdecimal() else value
    return result


def container_state(container):
    output = subprocess.run(["docker", "inspect", "-f", "{{json .State}}", container],
                            capture_output=True, text=True)
    if output.returncode:
        return {}
    try:
        return json.loads(output.stdout)
    except json.JSONDecodeError:
        return {}


def proc_usage(container):
    try:
        process_stat = subprocess.run(["docker", "exec", container, "cat", "/proc/1/stat"],
                                      capture_output=True, text=True, check=True).stdout
        process_fields = process_stat[process_stat.rfind(")") + 2:].split()
        smaps = subprocess.run(["docker", "exec", container, "cat", "/proc/1/smaps_rollup"],
                                capture_output=True, text=True, check=True).stdout
        pss = re.search(r"^Pss:\s+(\d+) kB", smaps, re.M)
        return {"rssBytes": int(process_fields[21]) * os.sysconf("SC_PAGE_SIZE"),
                "pssBytes": int(pss.group(1)) * 1024 if pss else None}
    except Exception:
        return {}


def oha(url, method, body, headers, duration, rate, args, max_concurrency=None):
    cap = args.loadgen_max_concurrency if max_concurrency is None else max_concurrency
    command = ["oha", "--no-tui", "--output-format", "json", "--worker-threads", "4", "-w",
               "--latency-correction", "-z", f"{duration}s", "-q", str(rate),
               "-c", str(max(16, min(cap, rate * args.timeout))),
               "-t", f"{args.timeout}s"]
    if body is not None:
        command += ["-m", method, "-T", "application/json", "-d", body]
    for name, value in headers.items():
        command += ["-H", f"{name}: {value}"]
    command.append(url)
    try:
        output = run(command, capture_output=True, timeout=duration + args.timeout + 20).stdout
    except subprocess.SubprocessError as error:
        raise RuntimeError(f"oha failed: {type(error).__name__}") from error
    return json.loads(output)


def edge_load(target, headers, duration, rate, args):
    public_url = target.rsplit("/", 1)[0] + "/public"
    public_headers = {"accept-encoding": headers["accept-encoding"]}
    public_concurrency = max(16, args.loadgen_max_concurrency // 5)
    private_concurrency = max(16, args.loadgen_max_concurrency - public_concurrency)
    with ThreadPoolExecutor(max_workers=2) as pool:
        pending = pool.submit(
            oha, public_url, "GET", None, public_headers, duration, rate // 5, args, public_concurrency)
        private = oha(target, "GET", None, headers, duration, rate - rate // 5, args, private_concurrency)
        public = pending.result()
    return {
        "public": public, "private": private,
        **{key: dict(Counter(private[key]) + Counter(public[key]))
           for key in ("statusCodeDistribution", "errorDistribution")},
        "latencyPercentiles": {
            key: max(private["latencyPercentiles"][key], public["latencyPercentiles"][key])
            for key in ("p50", "p95", "p99")
        },
    }


def verify_edge(adapter, target, headers, encoding, level):
    try:
        http(target, headers={"authorization": "Bearer invalid"})
        raise AssertionError("invalid JWT accepted")
    except urllib.error.HTTPError as error:
        assert error.code == 401
    private = verify_compression(target, encoding, level, headers)
    assert 16384 <= private["identityBytes"] <= 32768
    public = target.rsplit("/", 1)[0] + "/public"
    assert verify_compression(public, encoding, level) == private
    for url, request_headers in ((target, headers), (public, {"accept-encoding": encoding})):
        _, response, _ = http(url, headers=request_headers)
        assert int(header_value(response, "x-ratelimit-remaining")) >= 0
        if adapter in ("nestjx", "nestjx-native") and url == public:
            assert header_value(response, "x-nestjx-cache") == "HIT"
    return private


def verify_compression(url, encoding, level, request_headers=None):
    request_headers = request_headers or {}
    status, identity_headers, identity_body = http(url, headers={**request_headers, "accept-encoding": "identity"})
    assert status == 200
    assert not header_value(identity_headers, "Content-Encoding")
    identity_payload = json.loads(identity_body)
    assert len(identity_payload["items"]) == 128
    if not encoding:
        return {"encoding": "identity", "level": level, "compressedBytes": len(identity_body),
                "identityBytes": len(identity_body), "contentEncoding": header_value(identity_headers, "Content-Encoding")}
    import gzip
    status, headers, body = http(url, headers={**request_headers, "accept-encoding": encoding})
    assert status == 200
    assert header_value(headers, "Content-Encoding") == encoding, headers
    if encoding == "gzip":
        decoded = gzip.decompress(body)
    else:
        decoded = subprocess.run(["node", "-e",
                                  "const z=require('node:zlib');let a=[];process.stdin.on('data',x=>a.push(x));process.stdin.on('end',()=>process.stdout.write(z.brotliDecompressSync(Buffer.concat(a))))"],
                                 input=body, capture_output=True, check=True).stdout
    assert json.loads(decoded) == identity_payload
    return {"encoding": encoding, "level": level, "contentEncoding": header_value(headers, "Content-Encoding"),
            "compressedBytes": len(body),
            "identityBytes": len(identity_body)}


def main():
    global JWT
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adapters", nargs="+", choices=ADAPTERS, default=list(DEFAULT_ADAPTERS))
    parser.add_argument("--profiles", nargs="+", type=int, default=list(range(6)), help="profile indices 0..5")
    parser.add_argument("--scenarios", nargs="+", choices=SPECS,
                        default=[*SCENARIOS, "compression"])
    parser.add_argument("--rates", nargs="+", type=int, default=[100 * 2**i for i in range(11)])
    parser.add_argument("--duration", type=int, default=30)
    parser.add_argument("--timeout", type=int, default=2)
    parser.add_argument("--loadgen-max-concurrency", type=int, default=512)
    parser.add_argument("--warmup", type=int, default=5)
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--max-error-rate", type=float, default=0.0)
    parser.add_argument("--slo-p95", type=float, default=50)
    parser.add_argument("--slo-p99", type=float, default=100)
    parser.add_argument("--compression-levels", nargs="+", type=int, default=[1, 5, 9])
    parser.add_argument("--encodings", nargs="+", choices=("identity", "gzip", "br"),
                        help="Optional subset of encodings for compression/edge-offload scenarios")
    parser.add_argument("--monthly-requests", type=int)
    parser.add_argument("--cpu-usd-per-vcpu-hour", type=float)
    parser.add_argument("--memory-usd-per-gib-hour", type=float)
    parser.add_argument("--egress-gb-per-million", type=float)
    parser.add_argument("--egress-usd-per-gb", type=float)
    parser.add_argument("--fixed-instance-usd-per-hour", type=float)
    parser.add_argument("--instance-vcpu", type=float)
    parser.add_argument("--instance-memory-mib", type=int)
    parser.add_argument("--cpuset-cpus", help="Docker CPU list for isolating concurrent runs")
    parser.add_argument("--node-image", default="node:24-bookworm-slim")
    parser.add_argument("--database-url")
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    atexit.register(cleanup_postgres)
    if not args.compression_levels or any(level < 0 or level > 9 for level in args.compression_levels):
        parser.error("compression levels must be between 0 and 9 for equivalent gzip/Brotli settings")
    args.compression_level = args.compression_levels[0]
    if (not args.rates or any(rate <= 0 for rate in args.rates) or args.duration <= 0
            or args.repetitions <= 0 or args.loadgen_max_concurrency < 16):
        parser.error("rates, duration, and repetitions must be positive")
    if args.rates != sorted(set(args.rates)):
        parser.error("rates must be strictly increasing")
    if "edge-offload" in args.scenarios and any(rate % 5 for rate in args.rates):
        parser.error("edge-offload requires rates divisible by five")
    if "edge-offload" in args.scenarios and args.loadgen_max_concurrency < 32:
        parser.error("edge-offload requires loadgen-max-concurrency >= 32")
    if args.warmup < 0:
        parser.error("warmup cannot be negative")
    if args.monthly_requests is not None and args.monthly_requests <= 0:
        parser.error("monthly-requests must be positive")
    if args.monthly_requests is not None:
        resource_prices = (args.cpu_usd_per_vcpu_hour, args.memory_usd_per_gib_hour)
        if args.egress_usd_per_gb is None:
            parser.error("cost modeling requires an explicit --egress-usd-per-gb")
        if args.fixed_instance_usd_per_hour is None and any(price is None for price in resource_prices):
            parser.error("cost modeling requires both resource prices or a fixed-instance price")
        if args.fixed_instance_usd_per_hour is not None and any(price is not None for price in resource_prices):
            parser.error("choose resource-based or fixed-instance pricing, not both")
        if any(value is not None and value < 0 for value in (
            args.cpu_usd_per_vcpu_hour, args.memory_usd_per_gib_hour,
            args.egress_usd_per_gb, args.egress_gb_per_million,
        )):
            parser.error("prices and egress volume cannot be negative")
        if args.fixed_instance_usd_per_hour is not None and args.fixed_instance_usd_per_hour <= 0:
            parser.error("fixed-instance-usd-per-hour must be positive")
    if platform.system() != "Linux" or shutil.which("docker") is None or shutil.which("oha") is None:
        parser.error("requires Linux, Docker, and oha installed on the host")
    if "edge-offload" in args.scenarios and args.encodings and "identity" in args.encodings:
        parser.error("edge-offload requires compressed encodings (gzip or br)")
    try:
        validate_adapter_scenarios(args.adapters, args.scenarios)
    except ValueError as error:
        parser.error(str(error))
    if not args.skip_build:
        if any(a != "nestjx-native" for a in args.adapters):
            run(["bun", "x", "tsc", "-p", "benchmarks"], cwd=ROOT)
        if "nestjx-native" in args.adapters:
            run(["cargo", "build", "--release", "--locked", "-p", "nestjx-bench-native"], cwd=ROOT)
    args.oha_version = run(["oha", "--version"], capture_output=True).stdout.strip()
    arch_name = {"x86_64": "x64", "aarch64": "arm64"}.get(platform.machine())
    if not arch_name:
        parser.error(f"unsupported Linux architecture for native addon hash: {platform.machine()}")
    native_binary = f"packages/native/nestjx.linux-{arch_name}-gnu.node"
    if any(a != "nestjx-native" for a in args.adapters) and not (ROOT / native_binary).is_file():
        parser.error(f"compiled native binary not found: {native_binary}")
    if "nestjx-native" in args.adapters:
        if not (ROOT / NATIVE_BENCH_BINARY).is_file():
            parser.error(f"compiled nestjx-native benchmark binary not found: {NATIVE_BENCH_BINARY}")
        preflight_native_binary(args.node_image, NATIVE_BENCH_BINARY)
    if any(s in args.scenarios for s in ("postgres", "authenticated-postgres", "mixed")):
        args.database_url = args.database_url or ensure_postgres()
    binary_hash_paths = []
    if (ROOT / native_binary).is_file():
        binary_hash_paths.append(native_binary)
    if (ROOT / "benchmarks/dist/cost-efficiency/server.mjs").is_file():
        binary_hash_paths.append("benchmarks/dist/cost-efficiency/server.mjs")
    if (ROOT / NATIVE_BENCH_BINARY).is_file():
        binary_hash_paths.append(NATIVE_BENCH_BINARY)
    build_info = {
        "sourceCommit": run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True).stdout.strip(),
        "workingTreeDirty": bool(run(["git", "status", "--porcelain"], cwd=ROOT,
                                     capture_output=True).stdout.strip()),
        "sourceFileHashes": {p: sha(ROOT / p) for p in (
            "package.json", "benchmarks/cost-efficiency/server.mts",
            "benchmarks/cost-efficiency/run.py", "benchmarks/cost-efficiency/cost-model.py",
            "benchmarks/cost-efficiency/native/Cargo.toml",
            "benchmarks/cost-efficiency/native/src/lib.rs",
            "benchmarks/cost-efficiency/native/src/main.rs")},
        "binaryHashes": {p: sha(ROOT / p) for p in binary_hash_paths},
        "nativeBenchBinary": NATIVE_BENCH_BINARY if "nestjx-native" in args.adapters else None,
        "runtime": run(["node", "--version"], capture_output=True).stdout.strip(),
        "nodeBinarySha256": sha(shutil.which("node")),
        "applicationRuntime": run(["docker", "run", "--rm", "--entrypoint", "node",
                                   args.node_image, "--version"], capture_output=True).stdout.strip(),
        "nodeEnvironment": "production",
        "bun": run(["bun", "--version"], capture_output=True).stdout.strip(),
        "rustc": run(["rustc", "--version"], capture_output=True).stdout.strip(),
        "frameworkVersions": {name: package_version(name) for name in (
            "@nestjs/common", "@nestjs/core", "@nestjs/platform-express",
            "@nestjs/platform-fastify", "@nestjs/platform-node", "nestjx",
            "compression", "@fastify/compress", "class-validator", "pg")},
        "lockfileHashes": {name: sha(ROOT / name) for name in ("bun.lock", "Cargo.lock")},
        "nativeBinary": native_binary,
        "hardware": {"platform": platform.platform(), "machine": platform.machine(),
                     "cpu": next((line.split(":", 1)[1].strip() for line in
                                  Path("/proc/cpuinfo").read_text().splitlines()
                                  if line.startswith("model name")), platform.processor()),
                     "logicalCpuCount": os.cpu_count(),
                     "memoryBytes": os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")},
        "postgresRuntime": "postgres:16-alpine" if PG_STARTED else
                           ("external DATABASE_URL" if args.database_url else None),
        "postgresVersion": PG_VERSION,
        "postgresImageId": run(["docker", "image", "inspect", "postgres:16-alpine", "--format", "{{.Id}}"],
                               capture_output=True).stdout.strip() if PG_STARTED else None,
        "docker": run(["docker", "version", "--format", "{{.Server.Version}}"], capture_output=True).stdout.strip(),
        "dockerImageId": run(["docker", "image", "inspect", args.node_image, "--format", "{{.Id}}"],
                             capture_output=True).stdout.strip(),
        "loadGeneratorBinarySha256": sha(shutil.which("oha")),
        "startedAt": datetime.now(timezone.utc).isoformat(),
        "slo": {"p95Ms": args.slo_p95, "p99Ms": args.slo_p99, "maxUnexpectedErrorRate": args.max_error_rate},
    }
    JWT = run(["node", "-e", "const c=require('node:crypto');const b=x=>Buffer.from(JSON.stringify(x)).toString('base64url');const h=b({alg:'HS256',typ:'JWT'}),p=b({sub:'benchmark',iss:'benchmark',aud:'catalog',exp:Math.floor(Date.now()/1000)+86400});process.stdout.write(h+'.'+p+'.'+c.createHmac('sha256','nestjx-cost-benchmark-local-secret').update(h+'.'+p).digest('base64url'))"],
              capture_output=True).stdout
    records = []
    for adapter in args.adapters:
        for pi in args.profiles:
            if pi < 0 or pi >= len(PROFILES):
                parser.error("profile indices must be 0..5")
            for scenario in args.scenarios:
                variants = scenario_variants(scenario, args.compression_levels, args.encodings)
                for encoding, level in variants:
                    args.compression_level = level if level is not None else args.compression_levels[0]
                    records.extend(ramp(adapter, PROFILES[pi], scenario, args, build_info["slo"],
                                        encoding, level))
            print(f"completed {adapter}, profile {pi}", flush=True)
    RESULTS.mkdir(parents=True, exist_ok=True)
    path = RESULTS / f"cost-efficiency-{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%fZ')}.json"
    settings = vars(args).copy()
    settings["database_url"] = "<configured>" if args.database_url else None
    with path.open("x") as output:
        output.write(json.dumps({"schemaVersion": 1, "metadata": build_info,
                                 "settings": settings, "records": records}, indent=2) + "\n")
    print(path)
    if args.monthly_requests is not None:
        model_command = [
            "python3", str(ROOT / "benchmarks/cost-efficiency/cost-model.py"), str(path),
            "--monthly-requests", str(args.monthly_requests),
            "--egress-usd-per-gb", str(args.egress_usd_per_gb),
        ]
        if args.cpu_usd_per_vcpu_hour is not None:
            model_command += ["--cpu-usd-per-vcpu-hour", str(args.cpu_usd_per_vcpu_hour)]
        if args.memory_usd_per_gib_hour is not None:
            model_command += ["--memory-usd-per-gib-hour", str(args.memory_usd_per_gib_hour)]
        if args.egress_gb_per_million is not None:
            model_command += ["--egress-gb-per-million", str(args.egress_gb_per_million)]
        if args.fixed_instance_usd_per_hour is not None:
            model_command += ["--fixed-instance-usd-per-hour", str(args.fixed_instance_usd_per_hour)]
        if args.instance_vcpu is not None:
            model_command += ["--instance-vcpu", str(args.instance_vcpu)]
        if args.instance_memory_mib is not None:
            model_command += ["--instance-memory-mib", str(args.instance_memory_mib)]
        model = run(model_command, cwd=ROOT, capture_output=True).stdout
        cost_path = path.with_name(path.stem + "-cost.json")
        with cost_path.open("x") as output:
            output.write(model)
        print(cost_path)


if __name__ == "__main__":
    main()
