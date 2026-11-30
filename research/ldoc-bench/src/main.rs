//! A deliberately narrow research benchmark, not a runtime benchmark.
//! ASCII data, byte/scalar positions coincide. Every edit retains the old value.
use std::{hint::black_box, sync::Arc, time::Instant};
use ropey::Rope;
const CHUNK:usize=64*1024;
fn median(mut t:Vec<u128>)->u128 {t.sort_unstable();t[t.len()/2]}
fn timed<T>(reps:usize,mut f:impl FnMut()->T)->u128 {
    median((0..reps).map(|_|{let start=Instant::now();let value=black_box(f());let elapsed=start.elapsed().as_nanos();drop(value);elapsed}).collect())
}
fn arc_edit(s:&str,at:usize)->Arc<str>{let mut out=String::with_capacity(s.len()+1);out.push_str(&s[..at]);out.push('X');out.push_str(&s[at..]);Arc::from(out)}
fn gap_edit(s:&[u8],at:usize)->Vec<u8>{// Clone input, create a 64-byte gap at end, move it to cursor, insert.
 let mut v=Vec::with_capacity(s.len()+64);v.extend_from_slice(s);v.resize(s.len()+64,0);v.copy_within(at..s.len(),at+64);v[at]=b'X';v
}
fn main(){println!("bytes,reps,model,clone_ns,insert_start_ns,insert_mid_ns,insert_end_ns,materialize_after_mid_ns");
 for n in [1024,64*1024,256*1024,1024*1024,10*1024*1024,100*1024*1024] {
  let reps=if n>=100*1024*1024{3}else if n>=10*1024*1024{7}else{31};
  let text="a".repeat(n); let arc:Arc<str>=Arc::from(text.as_str()); let rope=Rope::from_str(&text);let segments:Vec<Arc<str>>=text.as_bytes().chunks(CHUNK).map(|x|Arc::from(std::str::from_utf8(x).unwrap())).collect();
  let positions=[0,n/2,n];
  // Piece table: three shared byte spans (original prefix, inserted byte, suffix).
  // Single edit only; this deliberately excludes fragmentation and compaction.
  let piece=|at:usize| [(arc.clone(),0,at),(Arc::<str>::from("X"),0,1),(arc.clone(),at,n)];
  let segment=|at:usize| {let mut v=segments.clone();if at==n{v.push(Arc::from("X"));}else{let idx=at/CHUNK;let within=at%CHUNK;v[idx]=arc_edit(&v[idx],within);}v};
  let rope_edit=|at:usize|{let mut v=rope.clone();v.insert_char(at,'X');v};
  let string_edit=|at:usize|{let mut v=text.clone();v.insert(at,'X');v};
  assert_eq!(rope_edit(n/2).to_string(),string_edit(n/2));assert_eq!(arc_edit(&arc,n/2).as_ref(),string_edit(n/2));
  assert_eq!(segment(n/2).iter().map(|x|x.as_ref()).collect::<String>(),string_edit(n/2));
  let p=piece(n/2); assert_eq!(p.iter().map(|(s,a,b)|&s[*a..*b]).collect::<String>(),string_edit(n/2));
  let gap=gap_edit(text.as_bytes(),n/2);assert_eq!([&gap[..n/2+1],&gap[n/2+64..]].concat(),string_edit(n/2).as_bytes());
  let report=|model:&str,clone:u128,edits:[u128;3],flat:u128|println!("{n},{reps},{model},{clone},{},{},{},{flat}",edits[0],edits[1],edits[2]);
  report("rust_string",timed(reps,||text.clone()),positions.map(|i|timed(reps,||string_edit(i))),timed(reps,||string_edit(n/2)));
  report("arc_flat",timed(reps,||arc.clone()),positions.map(|i|timed(reps,||arc_edit(&arc,i))),timed(reps,||arc_edit(&arc,n/2).to_string()));
  report("ropey",timed(reps,||rope.clone()),positions.map(|i|timed(reps,||rope_edit(i))),timed(reps,||rope_edit(n/2).to_string()));
  report("piece_one_edit",timed(reps,||arc.clone()),positions.map(|i|timed(reps,||piece(i))),timed(reps,||piece(n/2).iter().map(|(s,a,b)|&s[*a..*b]).collect::<String>()));
  report("gap_copy",timed(reps,||text.as_bytes().to_vec()),positions.map(|i|timed(reps,||gap_edit(text.as_bytes(),i))),timed(reps,||{let g=gap_edit(text.as_bytes(),n/2);[&g[..n/2+1],&g[n/2+64..]].concat()}));
  report("segmented_64k",timed(reps,||segments.clone()),positions.map(|i|timed(reps,||segment(i))),timed(reps,||segment(n/2).iter().map(|s|s.as_ref()).collect::<String>()));
 }
}
