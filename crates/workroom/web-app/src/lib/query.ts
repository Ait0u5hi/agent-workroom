import { QueryClient } from "@tanstack/react-query";

// The page's cache of what it read from Workroom. The live connection says when a part is out of date; nothing is
// asked again on a timer or on focus.
export const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: Infinity, refetchOnWindowFocus: false, retry: 1 } },
});
