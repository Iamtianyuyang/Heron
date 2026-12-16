// Separate restart proof. This scenario never satisfies the next-calendar-day check.
import {checkSavedResearch} from "./research-next-day.mjs";
export default async function run(context){
  await checkSavedResearch(context,false);
}
