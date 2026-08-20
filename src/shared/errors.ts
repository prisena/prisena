export function errorMessage(error: unknown): string {
  if (error instanceof Error) {
    return error.message || "Request failed";
  }
  if (typeof error === "string") {
    return error || "Request failed";
  }
  if (typeof error !== "object" || error === null || Array.isArray(error)) {
    return "Request failed";
  }

  try {
    const message = (error as { message?: unknown }).message;
    return typeof message === "string" && message.length > 0
      ? message
      : "Request failed";
  } catch {
    return "Request failed";
  }
}
