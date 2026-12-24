import { serve } from "bun";
import index from "./index.html";

const isDevelopment =
  process.env.NODE_ENV !== "production" &&
  process.execArgv.some((flag) => flag === "--hot" || flag === "--watch");

const server = serve({
  routes: {
    "/*": index,
  },
  development: isDevelopment && {
    hmr: true,
    console: true,
  },
});

console.log(`NestJX website running at ${server.url}`);
