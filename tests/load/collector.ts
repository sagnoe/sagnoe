import { scenario } from "k6/execution";
import { SharedArray } from "k6/data";
import http from "k6/http";
import { check } from "k6";
import { Counter } from "k6/metrics";

const rate = Number(__ENV.RATE || 25);
const count = Number(__ENV.BATCH || 4);
const samples = __ENV.REPLAY
  ? new SharedArray("requests", () =>
      open(__ENV.REPLAY)
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line)),
    )
  : null;
const requests = new Counter("committed_requests");
const accepted = new Counter("acknowledged_reports");
const target = `http://127.0.0.1:${__ENV.COLLECTOR_PORT || 18080}/shop/reports`;
export const options = {
  summaryTrendStats: ["avg", "med", "p(95)", "p(99)", "max"],
  scenarios: {
    ingestion: {
      executor: "constant-arrival-rate",
      rate,
      timeUnit: "1s",
      duration: __ENV.DURATION || "10s",
      preAllocatedVUs: 16,
      maxVUs: 64,
    },
  },
  thresholds: {
    checks: ["rate==1"],
    dropped_iterations: ["count==0"],
    http_req_duration: ["p(95)<150", "p(99)<500"],
  },
};
// Vary fields that survive sanitization so compression sees distinct rows.
function report(n: number) {
  const url = "https://shop.test/checkout/" + n;
  const age = (n * 7919) % 60000;
  if (n % 10 === 0)
    return {
      type: "network-error",
      url,
      age,
      body: {
        phase: "connection",
        type: "tcp.timed_out",
        protocol: "h2",
        method: "GET",
        status_code: 0,
        elapsed_time: (n * 173) % 30000,
      },
    };
  return {
    type: "csp-violation",
    url,
    age,
    body: {
      documentURL: url,
      statusCode: 200,
      effectiveDirective: n % 3 ? "script-src-elem" : "img-src",
      disposition: n % 4 ? "report" : "enforce",
      blockedURL:
        n % 7 ? "https://cdn" + (n % 113) + ".test/script.js" : "inline",
      sourceFile: "https://assets" + (n % 17) + ".test/app.js",
      lineNumber: 1 + ((n * 673) % 12000),
      columnNumber: 1 + ((n * 31) % 500),
    },
  };
}

export default function () {
  const index = scenario.iterationInTest;
  const batch = samples
    ? samples[index % samples.length].map((item) => ({
        ...item,
        url: "https://shop.test/",
      }))
    : Array.from({ length: count }, (_, i) => report(index * count + i));
  const r = http.post(target, JSON.stringify(batch), {
    headers: { "Content-Type": "application/reports+json" },
  });
  const ok = check(r, { committed: (res) => res.status === 204 });
  requests.add(ok ? 1 : 0);
  accepted.add(ok ? batch.length : 0);
}
