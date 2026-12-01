import { mount } from "@vue/test-utils";
import { expect, it } from "vitest";
import ExperimentMetrics from "../ExperimentMetrics.vue";

it("places a long raw JSON metric on its own wrapping row and retains its complete text", () => {
  const raw = JSON.stringify({ samples: 800, steps: 20, paths: ["artifacts/very-long-unbreakable-sample-output-file.png"] });
  const wrapper = mount(ExperimentMetrics, { props: { metrics: [
    { name: "loss", value: "0.85" },
    { name: "parameters", value: raw },
    { name: "a_very_long_metric_name_without_breaks_用于验证换行", value: "42" },
  ] } });
  const rows = wrapper.findAll(".exp-metric");
  expect(rows).toHaveLength(3);
  expect(rows[0].classes()).not.toContain("is-wide");
  expect(rows[0].get("dd").text()).toBe("0.85");
  expect(rows[1].classes()).toContain("is-wide");
  expect(rows[1].get("dt").text()).toBe("parameters");
  expect(rows[1].get("dd").text()).toBe(raw);
  expect(rows[2].get("dt").text()).toBe("a_very_long_metric_name_without_breaks_用于验证换行");
});
