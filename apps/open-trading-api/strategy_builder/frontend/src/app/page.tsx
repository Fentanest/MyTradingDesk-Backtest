import { redirect } from "next/navigation";
import { APP_HOME_ROUTE } from "@/lib/app-flavor";

export default function Home() {
  redirect(APP_HOME_ROUTE);
}
