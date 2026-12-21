#!/usr/bin/env python3
"""Apply explicitly supplied pricing assumptions to a cost-efficiency result file."""
import argparse
import json
import math
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    parser.add_argument("--monthly-requests", type=int, required=True)
    parser.add_argument("--egress-gb-per-million", type=float)
    parser.add_argument("--egress-usd-per-gb", type=float, required=True)
    parser.add_argument("--cpu-usd-per-vcpu-hour", type=float)
    parser.add_argument("--memory-usd-per-gib-hour", type=float)
    parser.add_argument("--fixed-instance-usd-per-hour", type=float)
    parser.add_argument("--instance-vcpu", type=float)
    parser.add_argument("--instance-memory-mib", type=int)
    args = parser.parse_args()
    if args.monthly_requests <= 0:
        parser.error("monthly-requests must be positive")
    resource_prices = (args.cpu_usd_per_vcpu_hour, args.memory_usd_per_gib_hour)
    if args.fixed_instance_usd_per_hour is None and any(value is None for value in resource_prices):
        parser.error("provide both resource prices or a fixed-instance price")
    if args.fixed_instance_usd_per_hour is not None and any(value is not None for value in resource_prices):
        parser.error("choose resource-based or fixed-instance pricing, not both")
    prices = (args.cpu_usd_per_vcpu_hour, args.memory_usd_per_gib_hour,
              args.egress_usd_per_gb, args.egress_gb_per_million)
    if any(value is not None and value < 0 for value in prices):
        parser.error("prices and egress volume cannot be negative")
    if args.fixed_instance_usd_per_hour is not None and args.fixed_instance_usd_per_hour <= 0:
        parser.error("fixed-instance-usd-per-hour must be positive")
    if args.instance_vcpu is not None and args.instance_vcpu <= 0:
        parser.error("instance-vcpu must be positive")
    if args.instance_memory_mib is not None and args.instance_memory_mib <= 0:
        parser.error("instance-memory-mib must be positive")
    raw = json.loads(args.results.read_text())
    rows = [r for r in raw["records"] if "maximumSustainableOfferedRps" in r]
    output = {"pricingAssumptions": {
        "currency": "USD", "cpuUsdPerVcpuHour": args.cpu_usd_per_vcpu_hour,
        "memoryUsdPerGiBHour": args.memory_usd_per_gib_hour,
        "fixedInstanceUsdPerHour": args.fixed_instance_usd_per_hour,
        "egressUsdPerGB": args.egress_usd_per_gb,
        "egressGBPerMillionRequests": args.egress_gb_per_million,
        "monthlyRequests": args.monthly_requests,
        "monthHours": 730,
    }, "results": []}
    for row in rows:
        rate = row.get("maximumSustainableSuccessfulRps", row["maximumSustainableOfferedRps"])
        cpu, memory = row["profile"]["vCPU"], row["profile"]["memoryMiB"]
        samples = [r for r in raw["records"] if r.get("adapter") == row["adapter"]
                   and r.get("scenario") == row["scenario"] and r.get("profile") == row["profile"]
                   and r.get("compression") == row.get("compression")
                   and r.get("compressionLevel") == row.get("compressionLevel")
                   and r.get("offeredRps") == row["maximumSustainableOfferedRps"]
                   and r.get("passedSlo") and r.get("cpuSecondsPerMillion") is not None]
        samples.sort(key=lambda item: item["cpuSecondsPerMillion"])
        sample = samples[len(samples) // 2] if samples else None
        replicas = math.ceil(args.monthly_requests / (rate * 2_592_000)) if rate > 0 else None
        resource_pricing = args.fixed_instance_usd_per_hour is None
        cpu_cost = (sample["cpuSecondsPerMillion"] / 3600 * args.cpu_usd_per_vcpu_hour
                    if sample and resource_pricing else None)
        memory_monthly = (replicas * (memory / 1024) * 730 * args.memory_usd_per_gib_hour
                          if replicas is not None and resource_pricing else None)
        memory_cost = (memory_monthly / (args.monthly_requests / 1_000_000)
                       if memory_monthly is not None else None)
        measured_egress_gb = (
            sample.get("networkBytesPerResponse", 0) * 1_000_000 / 1_000_000_000 if sample else None
        )
        billed_egress_gb = args.egress_gb_per_million
        if billed_egress_gb is None:
            billed_egress_gb = measured_egress_gb or 0
        network_cost = billed_egress_gb * args.egress_usd_per_gb
        fixed_monthly = None
        resource_monthly = replicas * 730 * (
            cpu * args.cpu_usd_per_vcpu_hour
            + (memory / 1024) * args.memory_usd_per_gib_hour
        ) if replicas is not None and resource_pricing else None
        if args.fixed_instance_usd_per_hour is not None:
            if args.instance_vcpu and cpu > args.instance_vcpu or args.instance_memory_mib and memory > args.instance_memory_mib:
                replicas = None
            elif replicas is not None:
                fixed_monthly = replicas * args.fixed_instance_usd_per_hour * 730
        application_monthly = (
            fixed_monthly if args.fixed_instance_usd_per_hour is not None else resource_monthly
        )
        output["results"].append({
            "adapter": row["adapter"], "scenario": row["scenario"], "profile": row["profile"],
            "compression": row.get("compression") or ("identity" if row["scenario"] == "compression" else None),
            "compressionLevel": row.get("compressionLevel"),
            "minimumViableInstance": None,
            "maximumSustainableRps": rate,
            "replicasForMonthlyWorkload": replicas,
            "cpuCostUsdPerMillionRequests": cpu_cost,
            "memoryCostUsdPerMillionRequests": memory_cost,
            "measuredCpuSecondsPerMillionRequests": sample.get("cpuSecondsPerMillion") if sample else None,
            "networkEgressCostUsdPerMillionRequests": network_cost,
            "measuredResponseBodyEgressGBPerMillionRequests": measured_egress_gb,
            "billedEgressGBPerMillionRequests": billed_egress_gb,
            "monthlyEgressUsd": args.monthly_requests / 1_000_000 * network_cost,
            "monthlyApplicationInfrastructureUsd": application_monthly,
            "monthlyApplicationInfrastructurePricingModel": "fixed-instance" if args.fixed_instance_usd_per_hour is not None else "resource-based",
            "monthlyTotalInfrastructureUsd": application_monthly
            + args.monthly_requests / 1_000_000 * network_cost
            if application_monthly is not None else None,
        })
    groups = {}
    for result in output["results"]:
        groups.setdefault((result["adapter"], result["scenario"], result["compression"],
                           result["compressionLevel"]), []).append(result)
    demand_rps = args.monthly_requests / 2_592_000
    for group in groups.values():
        viable = [item for item in group if item["maximumSustainableRps"] >= demand_rps
                  and item["monthlyApplicationInfrastructureUsd"] is not None]
        minimum = min(viable, key=lambda item: item["monthlyApplicationInfrastructureUsd"]) if viable else None
        for item in group:
            item["minimumViableInstance"] = minimum["profile"] if minimum else None
    winners = []
    workloads = sorted({(item["scenario"], item["compression"], item["compressionLevel"])
                        for item in output["results"]}, key=str)
    for scenario, compression, level in workloads:
        viable = [item for item in output["results"] if
                  (item["scenario"], item["compression"], item["compressionLevel"]) ==
                  (scenario, compression, level)
                  and item["minimumViableInstance"] is not None
                  and item["monthlyTotalInfrastructureUsd"] is not None]
        winner = min(viable, key=lambda item: item["monthlyTotalInfrastructureUsd"]) if viable else None
        tied = [item for item in viable if winner and math.isclose(
            item["monthlyTotalInfrastructureUsd"], winner["monthlyTotalInfrastructureUsd"],
            rel_tol=1e-9, abs_tol=1e-9)]
        winners.append({
            "scenario": scenario,
            "compression": compression,
            "compressionLevel": level,
            "adapter": tied[0]["adapter"] if len(tied) == 1 else None,
            "tiedLowestCostAdapters": [item["adapter"] for item in tied],
            "profile": winner["minimumViableInstance"] if winner else None,
            "monthlyTotalInfrastructureUsd": winner["monthlyTotalInfrastructureUsd"] if winner else None,
            "basis": "lowest modeled monthly total among tested SLO-passing profiles",
        })
    output["lowestCostAdapterByScenario"] = winners
    output["disclaimer"] = "Model output reflects only supplied prices and measured rates; it is not a cloud-savings claim."
    print(json.dumps(output, indent=2))


if __name__ == "__main__":
    main()
