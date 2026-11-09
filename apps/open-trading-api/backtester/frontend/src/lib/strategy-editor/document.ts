// Pure document source lives in frontend-shared; generated copies are packaged
// in this frontend's existing Docker build context.
export { parseYamlToBuilderState, builderYamlErrorText } from "@/generated/frontend-shared/strategy/yamlImporter";
export { buildYamlStrategy, buildYamlString, serializeYamlStrategy } from "@/generated/frontend-shared/strategy/yamlSerializer";
export type { BuilderState } from "@/generated/frontend-shared/strategy/builder-types";
